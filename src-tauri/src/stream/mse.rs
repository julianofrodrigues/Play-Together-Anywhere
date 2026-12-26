//! (v0.6.0) Rota MSE da TV: vídeo e som em fMP4 pelo WebSocket da página `/tv`.
//!
//! Para navegadores de TV sem WebRTC (ou com WebRTC que não mostra imagem). A imagem é a mesma
//! já codificada para os amigos (`Taps::video`); só é reempacotada (`fmp4.rs`). O som é
//! codificado em AAC por TV (`aac_win.rs`), porque o MSE de muitas TVs não aceita Opus em MP4.
//!
//! Mensagens para a TV (no WebSocket dela):
//! - texto `{"type":"mseInit","codec":"avc1.42E01F","audio":true,"width":1920,"height":1080}`
//!   e, logo depois, o segmento de inicialização em binário. Uma nova `mseInit` (resolução mudou)
//!   pede um `SourceBuffer` novo.
//! - binário: fragmentos `moof`+`mdat` (vídeo ou som).
//!
//! **Fila:** o WebSocket não tem controle de congestionamento próprio. Acima de
//! `MSE_QUEUE_LIMIT` bytes esperando envio, os quadros são descartados até o próximo
//! quadro-chave (pedido na hora), para o atraso não crescer.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::Notify;

use super::fmp4::{self, VideoConfig, VIDEO_TIMESCALE, VIDEO_TRACK};
use super::media::MediaPipeline;
use super::sender::{ViewerEvent, ViewerEventFn};
use crate::transport::Frame;

/// Bytes na fila do WebSocket acima dos quais os quadros são descartados (~2 s a 20 Mbit/s).
pub const MSE_QUEUE_LIMIT: usize = 5 * 1024 * 1024;

/// Saída para o WebSocket de uma TV, contando o que ainda não foi enviado.
#[derive(Clone)]
pub struct TvOut {
    pub tx: UnboundedSender<Frame>,
    /// Bytes binários enfileirados e ainda não escritos no soquete (o escritor desconta).
    pub queued: Arc<AtomicUsize>,
}

impl TvOut {
    pub fn text(&self, s: String) -> bool {
        self.tx.send(Frame::Text(s)).is_ok()
    }

    pub fn binary(&self, b: Vec<u8>) -> bool {
        self.queued.fetch_add(b.len(), Ordering::Relaxed);
        self.tx.send(Frame::Binary(b)).is_ok()
    }

    pub fn congested(&self) -> bool {
        self.queued.load(Ordering::Relaxed) > MSE_QUEUE_LIMIT
    }
}

/// Código do perfil H.264 para o `SourceBuffer` (`avc1.PPCCLL`).
pub fn codec_string(cfg: &VideoConfig) -> String {
    format!("avc1.{:02X}{:02X}{:02X}", cfg.sps[1], cfg.sps[2], cfg.sps[3])
}

pub fn init_message(cfg: &VideoConfig, audio: bool) -> String {
    serde_json::json!({ "type": "mseInit", "codec": codec_string(cfg), "audio": audio, "width": cfg.width, "height": cfg.height })
        .to_string()
}

/// Estado compartilhado entre a tarefa do vídeo e a thread do som de uma TV.
struct Shared {
    stop: AtomicBool,
    wake: Notify,
    /// O segmento de inicialização já foi enviado (o som pode começar).
    ready: AtomicBool,
    /// Muda a cada segmento de inicialização novo (o som recomeça o relógio).
    epoch: AtomicU32,
    sequence: AtomicU32,
}

impl Shared {
    fn next_seq(&self) -> u32 {
        self.sequence.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    }
}

pub struct MseViewer {
    shared: Arc<Shared>,
}

impl MseViewer {
    /// Começa a mandar a transmissão para a TV. `on_event` recebe `Connected` quando o primeiro
    /// quadro sai e `Closed` quando o WebSocket fecha.
    pub fn start(media: Arc<MediaPipeline>, out: TvOut, on_event: ViewerEventFn) -> Arc<Self> {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            wake: Notify::new(),
            ready: AtomicBool::new(false),
            epoch: AtomicU32::new(0),
            sequence: AtomicU32::new(0),
        });
        let (aac_tx, aac_rx) = tokio::sync::oneshot::channel::<bool>();
        spawn_audio(media.clone(), out.clone(), shared.clone(), aac_tx);
        let s = shared.clone();
        tokio::spawn(async move {
            // O som abre antes (para a `mseInit` dizer se há som). Sem resposta em 2 s, só imagem.
            let audio = tokio::time::timeout(Duration::from_secs(2), aac_rx).await.ok().and_then(|r| r.ok()).unwrap_or(false);
            video_loop(media, out, s, audio, on_event).await;
        });
        Arc::new(Self { shared })
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.wake.notify_waiters();
        self.shared.wake.notify_one();
    }
}

impl Drop for MseViewer {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn video_loop(media: Arc<MediaPipeline>, out: TvOut, s: Arc<Shared>, audio: bool, on_event: ViewerEventFn) {
    let mut rx = media.taps.video.subscribe();
    media.request_keyframe();
    let mut config: Option<VideoConfig> = None;
    let mut need_key = true;
    let mut time: u64 = 0;
    let mut announced = false;
    loop {
        if s.stop.load(Ordering::Relaxed) {
            break;
        }
        let f = tokio::select! {
            r = rx.recv() => r,
            _ = s.wake.notified() => continue,
            // Sem quadros (transmissão parada): confere `stop` de tempos em tempos.
            _ = tokio::time::sleep(Duration::from_millis(500)) => continue,
        };
        let f = match f {
            Ok(f) => f,
            Err(RecvError::Lagged(_)) => {
                need_key = true;
                media.request_keyframe();
                continue;
            }
            Err(RecvError::Closed) => break,
        };
        let nals = fmp4::nal_units(&f.data);
        let key = f.key || fmp4::is_keyframe(&nals);
        if key {
            // Primeiro quadro-chave, ou a resolução mudou: segmento de inicialização novo.
            if let Some(cfg) = fmp4::video_config(&nals) {
                if config.as_ref() != Some(&cfg) {
                    s.ready.store(false, Ordering::Relaxed);
                    s.epoch.fetch_add(1, Ordering::Relaxed);
                    let ok = out.text(init_message(&cfg, audio)) && out.binary(fmp4::init_segment(&cfg, audio.then_some(&fmp4::AAC_LC_48K_STEREO_ASC[..])));
                    if !ok {
                        break;
                    }
                    time = 0;
                    config = Some(cfg);
                    s.ready.store(true, Ordering::Relaxed);
                }
            }
        }
        if config.is_none() {
            media.request_keyframe();
            continue;
        }
        if need_key && !key {
            continue;
        }
        if out.congested() {
            // A TV (ou o Wi-Fi dela) não acompanha: espera esvaziar e recomeça num quadro-chave.
            need_key = true;
            media.request_keyframe();
            continue;
        }
        need_key = false;
        let sample = fmp4::to_length_prefixed(&nals);
        if sample.is_empty() {
            continue;
        }
        let ticks = ((f.duration.as_micros() as u64 * VIDEO_TIMESCALE as u64) / 1_000_000).clamp(1, VIDEO_TIMESCALE as u64) as u32;
        let frag = fmp4::fragment(s.next_seq(), VIDEO_TRACK, time, &[fmp4::Sample { data: &sample, duration: ticks, sync: key }]);
        time += ticks as u64;
        if !out.binary(frag) {
            break;
        }
        if !announced {
            announced = true;
            on_event(ViewerEvent::Connected);
        }
    }
    s.stop.store(true, Ordering::Relaxed);
    on_event(ViewerEvent::Closed);
}

#[cfg(windows)]
fn spawn_audio(media: Arc<MediaPipeline>, out: TvOut, s: Arc<Shared>, aac_ready: tokio::sync::oneshot::Sender<bool>) {
    use super::aac_win::{f32_to_i16, AacEncoder};
    use super::fmp4::AAC_FRAME_SAMPLES;
    use tokio::sync::broadcast::error::TryRecvError;

    let mut rx = media.taps.pcm.subscribe();
    let _ = std::thread::Builder::new().name("pta-tv-aac".into()).spawn(move || {
        let mut enc = match AacEncoder::new() {
            Ok(e) => {
                let _ = aac_ready.send(true);
                e
            }
            Err(_) => {
                let _ = aac_ready.send(false);
                return;
            }
        };
        let mut pcm16 = Vec::with_capacity(960);
        let mut time: u64 = 0;
        let mut epoch = u32::MAX;
        while !s.stop.load(Ordering::Relaxed) {
            let chunk = match rx.try_recv() {
                Ok(c) => c,
                Err(TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(4));
                    continue;
                }
                Err(TryRecvError::Lagged(_)) => continue,
                Err(TryRecvError::Closed) => break,
            };
            pcm16.clear();
            f32_to_i16(&chunk, &mut pcm16);
            let Ok(frames) = enc.encode(&pcm16) else { break };
            if !s.ready.load(Ordering::Relaxed) {
                continue;
            }
            let now = s.epoch.load(Ordering::Relaxed);
            if now != epoch {
                // Segmento de inicialização novo: o som recomeça junto com a imagem.
                epoch = now;
                time = 0;
            }
            for f in frames {
                // Na fila cheia o som também é descartado, mas o relógio anda (sem atraso acumulado).
                if !out.congested() {
                    let frag =
                        fmp4::fragment(s.next_seq(), fmp4::AUDIO_TRACK, time, &[fmp4::Sample { data: &f, duration: AAC_FRAME_SAMPLES, sync: true }]);
                    if !out.binary(frag) {
                        s.stop.store(true, Ordering::Relaxed);
                        break;
                    }
                }
                time += AAC_FRAME_SAMPLES as u64;
            }
        }
    });
}

/// (v0.6.0) Fora do Windows (celular como host) não há codificador AAC: a TV pela rota MSE
/// recebe só a imagem.
#[cfg(not(windows))]
fn spawn_audio(_: Arc<MediaPipeline>, _: TvOut, _: Arc<Shared>, aac_ready: tokio::sync::oneshot::Sender<bool>) {
    let _ = aac_ready.send(false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::LinkKind;
    use crate::stream::media::SendParams;
    use std::sync::Mutex;

    fn sps_1280x720() -> Vec<u8> {
        // Baseline 3.1, 1280x720 (80x45 macroblocos), sem recorte. Montado bit a bit.
        let mut bits: Vec<u8> = Vec::new();
        let mut put = |v: u32, n: u32| (0..n).rev().for_each(|i| bits.push(((v >> i) & 1) as u8));
        let ue = |put: &mut dyn FnMut(u32, u32), v: u32| {
            let x = v + 1;
            let len = 32 - x.leading_zeros();
            put(0, len - 1);
            put(x, len);
        };
        put(66, 8);
        put(0xC0, 8);
        put(31, 8);
        ue(&mut put, 0);
        ue(&mut put, 0);
        ue(&mut put, 2);
        ue(&mut put, 1);
        put(0, 1);
        ue(&mut put, 79);
        ue(&mut put, 44);
        put(1, 1);
        put(1, 1);
        put(0, 1);
        put(0, 1);
        put(1, 1);
        while bits.len() % 8 != 0 {
            bits.push(0);
        }
        let mut out = vec![0x67];
        out.extend(bits.chunks(8).map(|c| c.iter().fold(0u8, |a, b| (a << 1) | b)));
        out
    }

    fn keyframe() -> Vec<u8> {
        let mut v = vec![0, 0, 0, 1];
        v.extend(sps_1280x720());
        v.extend([0, 0, 0, 1, 0x68, 0xCE, 0x3C, 0x80, 0, 0, 0, 1, 0x65, 0x88, 0x84, 0x21]);
        v
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_tv_gets_init_then_fragments_and_drops_frames_when_congested() {
        let media = MediaPipeline::new(SendParams::for_route(LinkKind::Lan));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let out = TvOut { tx, queued: queued.clone() };
        let viewer = MseViewer::start(media.clone(), out, Arc::new(move |e| ev.lock().unwrap().push(e)));
        // Espera a inscrição (o som responde em até 2 s).
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while media.taps.video.receiver_count() == 0 && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(media.take_keyframe_request(), "a TV nova pede um quadro-chave");
        // Quadro P antes do quadro-chave: ignorado.
        media.taps.publish_video(&[0, 0, 0, 1, 0x41, 1, 2, 3], Duration::from_millis(16), false);
        media.taps.publish_video(&keyframe(), Duration::from_millis(16), true);
        media.taps.publish_video(&[0, 0, 0, 1, 0x41, 9, 9, 9], Duration::from_millis(16), false);

        let mut got = Vec::new();
        while got.len() < 4 {
            match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
                Ok(Some(f)) => got.push(f),
                _ => break,
            }
        }
        // Texto mseInit, segmento de inicialização, fragmento do quadro-chave e do quadro P.
        let Frame::Text(init) = &got[0] else { panic!("primeiro vem o texto mseInit: {got:?}") };
        assert!(init.contains("\"mseInit\"") && init.contains("avc1.42C01F") && init.contains("\"width\":1280"), "{init}");
        let Frame::Binary(seg) = &got[1] else { panic!("depois o segmento de inicialização") };
        assert_eq!(&seg[4..8], b"ftyp");
        let Frame::Binary(f1) = &got[2] else { panic!() };
        assert_eq!(&f1[4..8], b"moof");
        assert!(f1.windows(4).any(|w| w == [0x65, 0x88, 0x84, 0x21]), "o quadro-chave vai no mdat");
        assert!(matches!(&got[3], Frame::Binary(b) if b.windows(3).any(|w| w == [9, 9, 9])));
        assert!(events.lock().unwrap().contains(&ViewerEvent::Connected));

        // Fila cheia: o quadro P é descartado e um quadro-chave é pedido.
        queued.store(MSE_QUEUE_LIMIT + 1, Ordering::Relaxed);
        media.taps.publish_video(&[0, 0, 0, 1, 0x41, 7, 7, 7], Duration::from_millis(16), false);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(media.take_keyframe_request());
        while let Ok(f) = rx.try_recv() {
            assert!(!matches!(&f, Frame::Binary(b) if b.windows(3).any(|w| w == [7, 7, 7])), "quadro descartado não sai");
        }

        viewer.stop();
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(events.lock().unwrap().contains(&ViewerEvent::Closed));
    }

    #[test]
    fn the_codec_string_comes_from_the_sps() {
        let cfg = VideoConfig { sps: vec![0x67, 0x64, 0x00, 0x2A, 0], pps: vec![0x68], width: 1920, height: 1080 };
        assert_eq!(codec_string(&cfg), "avc1.64002A");
        let msg: serde_json::Value = serde_json::from_str(&init_message(&cfg, false)).unwrap();
        assert_eq!(msg["type"], "mseInit");
        assert_eq!(msg["audio"], false);
    }
}
