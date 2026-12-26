//! Captura e codificação de uma transmissão, compartilhadas por todos os
//! amigos que assistem.
//!
//! A imagem e o som são capturados e codificados **uma vez**. As trilhas
//! (`TrackLocalStaticSample`) entram em uma conexão WebRTC por amigo
//! (`sender.rs`); o webrtc-rs copia cada pacote para todas elas. O upload
//! cresce com o número de amigos, mas a CPU e a GPU não.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use webrtc::api::media_engine::{MIME_TYPE_H264, MIME_TYPE_OPUS};
use webrtc::rtp_transceiver::rtp_codec::RTCRtpCodecCapability;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

use crate::controllers::LinkKind;

/// O que transmitir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CaptureSource {
    /// O monitor principal inteiro.
    Monitor,
    /// Só uma janela (id vindo de `stream_windows`).
    Window { id: u64 },
    /// (v0.5.5) A tela e o som internos do **celular** que transmite. A captura e a codificação
    /// são nativas (Android `MediaProjection` + `MediaCodec`, iOS `ReplayKit`), e a mídia já
    /// codificada entra por `ingest.rs`.
    Device,
}

/// Qualidade da transmissão (depende de ser rede local ou Internet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendParams {
    pub fps: u32,
    pub video_bitrate: u32,
    pub audio_bitrate: i32,
    /// Acima desta largura, a imagem é reduzida pela metade (4K -> 1080p).
    pub max_width: u32,
}

impl SendParams {
    pub fn for_route(route: LinkKind) -> Self {
        match route {
            LinkKind::Lan => Self { fps: 60, video_bitrate: 20_000_000, audio_bitrate: 128_000, max_width: 2560 },
            LinkKind::Internet => Self { fps: 60, video_bitrate: 8_000_000, audio_bitrate: 96_000, max_width: 1920 },
        }
    }

    /// Com algum amigo pela Internet, todos recebem a qualidade da Internet
    /// (a imagem é codificada uma vez só).
    pub fn for_routes(routes: impl IntoIterator<Item = LinkKind>) -> Self {
        if routes.into_iter().any(|r| r == LinkKind::Internet) {
            Self::for_route(LinkKind::Internet)
        } else {
            Self::for_route(LinkKind::Lan)
        }
    }
}

/// (v0.5.4) Grupos de mídia (msid) diferentes para o vídeo e o som: sem lip sync no receptor.
pub const VIDEO_STREAM_ID: &str = "pta-screen";
pub const AUDIO_STREAM_ID: &str = "pta-audio";

/// (v0.5.4) Quadros de vídeo que cabem no buffer de taxa (VBV) do codificador. Com um buffer
/// pequeno, um quadro-chave não sai muitas vezes maior que um quadro comum: sem a rajada de
/// centenas de pacotes que estoura o buffer do roteador Wi-Fi (perda, travada e mais pedidos de
/// quadro-chave).
pub const VBV_FRAMES: u32 = 3;
/// (v0.5.4) Quadro-chave periódico a cada tantos segundos (antes, 2 s). Os pedidos do receptor
/// (perda) continuam gerando um na hora, limitados por `congestion::KeyframeGate`.
pub const GOP_SECONDS: u32 = 4;

/// (v0.5.4) Tamanho do buffer de taxa (VBV), em bits, para `bitrate` e `fps`.
pub fn vbv_bits(bitrate: u32, fps: u32) -> u32 {
    (bitrate / fps.max(1)).saturating_mul(VBV_FRAMES)
}

/// (v0.5.4) Redução da imagem: 2 (metade) quando a origem passa da largura máxima permitida.
pub fn capture_scale(source_width: u32, max_width: u32) -> u32 {
    if source_width > max_width.max(1) {
        2
    } else {
        1
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaUpdate {
    /// Primeiro quadro codificado (ou codificador recriado).
    Live { encoder: String, hardware: bool, width: u32, height: u32 },
    /// Aviso sem encerrar (por exemplo, sem som do sistema).
    Warning(String),
    /// A transmissão precisa acabar (janela fechada, captura impossível).
    Failed(String),
    /// (v0.6.0) Estado do som (de que app vem, ou por que está mudo). Separado do `Warning`,
    /// que a captura de vídeo apaga quando um problema dela passa.
    Audio(String),
}

/// (v0.6.0) Quadro H.264 já codificado (Annex B), entregue a quem não usa WebRTC (a rota MSE
/// da TV, `mse.rs`).
#[derive(Debug)]
pub struct TapFrame {
    pub data: Vec<u8>,
    pub duration: Duration,
    pub key: bool,
}

/// (v0.6.0) Saídas da mídia para a rota MSE. Sem ninguém inscrito, publicar não copia nada.
#[derive(Clone)]
pub struct Taps {
    pub video: tokio::sync::broadcast::Sender<Arc<TapFrame>>,
    /// PCM f32 intercalado, 48 kHz estéreo, em pedaços de 10 ms (já com o silêncio da janela escondida).
    pub pcm: tokio::sync::broadcast::Sender<Arc<Vec<f32>>>,
}

impl Taps {
    fn new() -> Self {
        // ~2 s de vídeo a 60 FPS e ~4 s de som: quem atrasa mais que isso perde quadros e espera o
        // próximo quadro-chave.
        Self { video: tokio::sync::broadcast::channel(120).0, pcm: tokio::sync::broadcast::channel(400).0 }
    }

    pub fn publish_video(&self, data: &[u8], duration: Duration, key: bool) {
        if self.video.receiver_count() > 0 {
            let _ = self.video.send(Arc::new(TapFrame { data: data.to_vec(), duration, key }));
        }
    }

    pub fn publish_pcm(&self, pcm: &[f32]) {
        if self.pcm.receiver_count() > 0 {
            let _ = self.pcm.send(Arc::new(pcm.to_vec()));
        }
    }
}

/// (v0.4.3) Erros seguidos de captura da tela inteira antes de desistir (100 ms cada, ~60 s).
#[cfg(windows)]
const MONITOR_MAX_ERRORS: u32 = 600;
/// (v0.4.3) Erros seguidos até avisar a interface (~0,5 s).
#[cfg(windows)]
const CAPTURE_WARN_AFTER: u32 = 5;
/// (v0.4.3) Quanto esperar por um primeiro quadro da janela antes de trocar para a tela inteira.
#[cfg(windows)]
const NO_FRAME_FALLBACK: Duration = Duration::from_secs(3);
/// (v0.4.3) Quanto tempo de quadros só pretos até trocar para a tela inteira.
#[cfg(windows)]
const BLACK_FALLBACK: Duration = Duration::from_secs(4);

/// (v0.4.4) De quanto em quanto tempo a captura confere se a janela foi fechada ou minimizada.
#[cfg(windows)]
const WINDOW_POLL: Duration = Duration::from_millis(100);

/// (v0.4.4) A janela escolhida está escondida, e quem assiste deve ver preto e ouvir silêncio?
///
/// - **Minimizada:** sempre. A captura de janela só teria a última imagem congelada,
///   e o pedido é tela preta e sem som até ela voltar.
/// - **Em segundo plano:** só quando a janela foi trocada pela tela inteira (jogo em
///   tela cheia exclusiva, veja `fell_back`). Nesse modo a captura mostra o monitor
///   inteiro, e sem isto quem assiste veria qualquer outra coisa que o host abrisse
///   por cima do jogo. Na captura de janela normal, a janela em segundo plano continua
///   aparecendo (o Windows entrega só ela, sem o que está por cima).
#[cfg(windows)]
fn hides_stream(state: super::wgc_win::WindowState, fell_back: bool) -> bool {
    use super::wgc_win::WindowState;
    match state {
        WindowState::Minimized => true,
        WindowState::Background => fell_back,
        WindowState::Foreground | WindowState::Gone => false,
    }
}

/// (v0.4.3) Roda `f` capturando um possível panic. Em vez de derrubar o app, o panic vira uma
/// mensagem de erro (e já foi gravado em `logs/pta.log` pelo `crashlog`).
#[cfg(windows)]
fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|p| {
        let msg = p
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "erro desconhecido".into());
        format!("Erro interno em {what}: {msg}")
    })
}

pub type MediaUpdateFn = Arc<dyn Fn(MediaUpdate) + Send + Sync>;

pub struct MediaPipeline {
    pub video: Arc<TrackLocalStaticSample>,
    pub audio: Arc<TrackLocalStaticSample>,
    force_key: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    bitrate: Arc<AtomicU32>,
    /// (v0.4.4) Janela transmitida escondida: vídeo preto e áudio em silêncio.
    blank: Arc<AtomicBool>,
    /// (v0.5.4) Largura máxima atual: a da rota ou a menor pedida por quem assiste.
    max_width: Arc<AtomicU32>,
    params: SendParams,
    /// (v0.6.0) De onde vem o som (definido antes de `start`).
    audio_plan: std::sync::Mutex<super::audio_target::AudioPlan>,
    /// (v0.6.0) Saídas para a rota MSE da TV.
    pub taps: Taps,
}

impl MediaPipeline {
    pub fn new(params: SendParams) -> Arc<Self> {
        let video = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_H264.to_owned(),
                clock_rate: 90_000,
                channels: 0,
                sdp_fmtp_line: "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f".to_owned(),
                rtcp_feedback: vec![],
            },
            "video".to_owned(),
            VIDEO_STREAM_ID.to_owned(),
        ));
        let audio = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_OPUS.to_owned(),
                clock_rate: 48_000,
                channels: 2,
                // Igual ao registrado por `register_default_codecs`, para casar o payload type.
                // O estéreo é pedido pelo player, na resposta (`stereo=1`).
                sdp_fmtp_line: "minptime=10;useinbandfec=1".to_owned(),
                rtcp_feedback: vec![],
            },
            "audio".to_owned(),
            // (v0.5.4) Grupo de mídia próprio para o som. Com o vídeo e o som no mesmo grupo
            // ("stream id"), o navegador sincroniza os dois (lip sync) e segura cada quadro até o
            // som correspondente sair do buffer de áudio, que é maior: dezenas de ms a mais de
            // atraso na imagem. Num jogo, imagem rápida vale mais que a sincronia perfeita.
            AUDIO_STREAM_ID.to_owned(),
        ));
        Arc::new(Self {
            video,
            audio,
            force_key: Arc::new(AtomicBool::new(true)),
            stop: Arc::new(AtomicBool::new(false)),
            bitrate: Arc::new(AtomicU32::new(params.video_bitrate)),
            blank: Arc::new(AtomicBool::new(false)),
            max_width: Arc::new(AtomicU32::new(params.max_width)),
            params,
            audio_plan: std::sync::Mutex::new(super::audio_target::AudioPlan::System),
            taps: Taps::new(),
        })
    }

    /// (v0.6.0) De onde vem o som. Vale para o próximo `start`.
    pub fn set_audio_plan(&self, plan: super::audio_target::AudioPlan) {
        *self.audio_plan.lock().unwrap_or_else(|p| p.into_inner()) = plan;
    }

    pub fn audio_plan(&self) -> super::audio_target::AudioPlan {
        self.audio_plan.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }


    /// (v0.5.4) Taxa da rota com que a transmissão começou (o teto do controle automático).
    pub fn route_bitrate(&self) -> u32 {
        self.params.video_bitrate
    }

    /// (v0.5.4) Largura máxima da imagem: nunca acima da da rota.
    pub fn set_max_width(&self, px: u32) {
        self.max_width.store(px.min(self.params.max_width), Ordering::Relaxed);
    }

    pub fn max_width(&self) -> u32 {
        self.max_width.load(Ordering::Relaxed)
    }

    /// Pede um quadro-chave (amigo novo conectou ou perdeu pacotes).
    pub fn request_keyframe(&self) {
        self.force_key.store(true, Ordering::Relaxed);
    }

    /// Ajusta a taxa de vídeo sem reiniciar o codificador.
    pub fn set_video_bitrate(&self, bps: u32) {
        self.bitrate.store(bps, Ordering::Relaxed);
    }

    pub fn video_bitrate(&self) -> u32 {
        self.bitrate.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// (v0.5.5) A transmissão foi encerrada (por `stop`, ou o codificador falhou).
    pub fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// (v0.5.5) Lê e zera o pedido de quadro-chave. Usado pelo codificador nativo do celular
    /// (`ingest::control`); no Windows o codificador lê a mesma marca por conta própria.
    pub fn take_keyframe_request(&self) -> bool {
        self.force_key.swap(false, Ordering::Relaxed)
    }

    /// (v0.5.5) Taxa de áudio da rota (Opus), para o codificador de áudio do celular.
    pub fn audio_bitrate(&self) -> i32 {
        self.params.audio_bitrate
    }

    /// Abre a fonte e começa a capturar. Bloqueia até a fonte abrir (ou
    /// falhar), para o erro aparecer na hora, antes de convidar os amigos.
    pub fn start(self: &Arc<Self>, source: CaptureSource, rt: tokio::runtime::Handle, up: MediaUpdateFn) -> Result<(), String> {
        // (v0.5.5) Celular: a mídia já vem codificada do código nativo (`ingest.rs`).
        if source == CaptureSource::Device {
            return super::ingest::begin(self.clone(), rt, up);
        }
        start_impl(self, source, rt, up)
    }
}

impl Drop for MediaPipeline {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
fn start_impl(m: &MediaPipeline, source: CaptureSource, rt: tokio::runtime::Handle, up: MediaUpdateFn) -> Result<(), String> {
    use std::time::Instant;
    use webrtc::media::Sample;

    use super::capture_win::{FrameSource, MonitorCapturer};
    use super::encoder_win::{self, EncoderParams, RawFrame};
    use super::opus::{OpusEncoder, FRAME_MS, MAX_PACKET};
    use super::pacer::AudioPacer;
    use super::wgc_win::WindowCapturer;

    let params = m.params;
    let t0 = Instant::now();

    // Vídeo: captura -> (caixa de 1 quadro, sempre o mais novo) -> codificador -> RTP.
    let frames = Arc::new(super::mailbox::Mailbox::<RawFrame>::new());
    let frames_tx = frames.clone();
    {
        let (stop, up, fk, rt, video, bitrate) =
            (m.stop.clone(), up.clone(), m.force_key.clone(), rt.clone(), m.video.clone(), m.bitrate.clone());
        let taps = m.taps.clone();
        let frames_rx = frames.clone();
        std::thread::Builder::new()
            .name("pta-encoder".into())
            .spawn(move || {
                let mut prev: Option<i64> = None;
                // Codificador atual; `None` depois de avisar a interface do primeiro quadro.
                let announce = std::cell::RefCell::new(None::<(String, bool, u32, u32)>);
                let ep = EncoderParams { fps: params.fps, bitrate: params.video_bitrate };
                // Um panic aqui encerra só esta transmissão (com aviso), não o app inteiro.
                let r = guarded("o codificador de vídeo", || encoder_win::run(
                    ep,
                    &frames_rx,
                    fk,
                    stop.clone(),
                    bitrate,
                    |i, w, h| *announce.borrow_mut() = Some((i.name.clone(), i.hardware, w, h)),
                    |f| {
                        let gap = prev.map(|p| f.time - p).unwrap_or(10_000_000 / params.fps as i64);
                        prev = Some(f.time);
                        let duration = Duration::from_nanos((gap.clamp(10_000, 10_000_000) * 100) as u64);
                        // Avisa "ao vivo" antes de enviar: quem recebe o primeiro quadro já encontra o estado certo.
                        if let Some((encoder, hardware, width, height)) = announce.borrow_mut().take() {
                            up(MediaUpdate::Live { encoder, hardware, width, height });
                        }
                        // (v0.6.0) A TV pela rota MSE recebe o mesmo quadro (sem codificar de novo).
                        taps.publish_video(&f.data, duration, f.key);
                        let _ = rt.block_on(video.write_sample(&Sample { data: f.data.into(), duration, ..Default::default() }));
                    },
                ))
                .and_then(|r| r);
                // Avisa a captura que não há mais quem codifique.
                frames_rx.close();
                if let Err(e) = r {
                    if !stop.swap(true, Ordering::Relaxed) {
                        up(MediaUpdate::Failed(e));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
    }

    // A fonte é aberta dentro da thread da captura (objetos COM ficam na thread que os criou);
    // o resultado da abertura volta por este canal.
    let (opened_tx, opened_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    {
        let (stop, up, fk, blank) = (m.stop.clone(), up.clone(), m.force_key.clone(), m.blank.clone());
        let max_width = m.max_width.clone();
        let up2 = up.clone();
        std::thread::Builder::new()
            .name("pta-capture".into())
            .spawn(move || {
                super::com_init();
                let opened: Result<Box<dyn FrameSource>, String> = match source {
                    CaptureSource::Monitor => MonitorCapturer::new().map(|c| Box::new(c) as Box<dyn FrameSource>),
                    CaptureSource::Window { id } => WindowCapturer::new(id).map(|c| Box::new(c) as Box<dyn FrameSource>),
                    // (v0.5.5) `start` já desviou a fonte `Device` para `ingest`; nunca chega aqui.
                    CaptureSource::Device => Err("A tela do celular não é capturada no Windows.".to_string()),
                };
                let window_id = match source {
                    CaptureSource::Window { id } => Some(id),
                    CaptureSource::Monitor | CaptureSource::Device => None,
                };
                let mut cap = match opened {
                    Ok(c) => {
                        let _ = opened_tx.send(Ok(()));
                        c
                    }
                    Err(e) => {
                        stop.store(true, Ordering::Relaxed);
                        frames_tx.close();
                        let _ = opened_tx.send(Err(e));
                        return;
                    }
                };
                let min_gap = Duration::from_micros(1_000_000 / params.fps.max(1) as u64);
                let mut buf = Vec::new();
                let mut latest: Option<(Vec<u8>, u32, u32)> = None;
                let mut fresh = false;
                let mut last_sent = Instant::now() - min_gap;
                let mut errors = 0u32;
                // (v0.4.3) Detecção de "tela preta": jogos em tela cheia exclusiva não
                // entregam imagem à captura de janela (WGC). Ela abre sem erro, mas
                // nunca manda quadro, ou manda só quadros pretos, e o receptor vê tela
                // preta com som. Nesses casos trocamos sozinhos para a captura da tela
                // inteira, que sempre enxerga o que o Windows mostra no monitor.
                let mut fell_back = false;
                let mut black_now = false; // o último quadro recebido era preto
                let mut watch_since = Instant::now(); // marco zero da espera por imagem útil
                // (v0.4.4) Janela escondida (minimizada, ou atrás de outra quando trocada pela
                // tela inteira): quem assiste vê preto e ouve silêncio. `saved` guarda a última
                // imagem de verdade para reaparecer na hora em que a janela volta.
                let mut hidden = false;
                let mut saved: Option<(Vec<u8>, u32, u32)> = None;
                let mut last_poll = Instant::now() - WINDOW_POLL;
                // Aviso "fixo" da transmissão (a troca para a tela inteira); os avisos
                // passageiros voltam para ele quando passam.
                let mut base_warning = String::new();
                // Um panic na captura encerra só esta transmissão (com aviso), não o app inteiro.
                let outcome = guarded("a captura de tela", || {
                while !stop.load(Ordering::Relaxed) {
                    if cap.closed() {
                        if !stop.swap(true, Ordering::Relaxed) {
                            up(MediaUpdate::Failed("A janela transmitida foi fechada.".into()));
                        }
                        return;
                    }
                    // (v0.4.4) Fonte "janela": confere a janela, mesmo depois da troca para a
                    // tela inteira. Antes, com a troca, fechar o jogo deixava quem assiste vendo
                    // a área de trabalho do host. Agora a transmissão acaba para todos. A fonte
                    // "tela inteira" (window_id = None) não passa por aqui e segue como antes.
                    if let Some(id) = window_id {
                        if last_poll.elapsed() >= WINDOW_POLL {
                            last_poll = Instant::now();
                            let state = super::wgc_win::window_state(id);
                            if state == super::wgc_win::WindowState::Gone {
                                if !stop.swap(true, Ordering::Relaxed) {
                                    up(MediaUpdate::Failed("A janela transmitida foi fechada.".into()));
                                }
                                return;
                            }
                            let hide = hides_stream(state, fell_back);
                            if hide != hidden {
                                hidden = hide;
                                blank.store(hide, Ordering::Relaxed);
                                if hide {
                                    let (w, h) = latest.as_ref().map(|l| (l.1, l.2)).unwrap_or((1280, 720));
                                    saved = latest.take();
                                    latest = Some(super::convert::black_nv12(w, h));
                                    up(MediaUpdate::Warning(
                                        "A janela transmitida está minimizada ou atrás de outra: quem assiste vê tela preta e sem som até ela voltar."
                                            .into(),
                                    ));
                                } else {
                                    latest = saved.take();
                                    up(MediaUpdate::Warning(base_warning.clone()));
                                }
                                // Mostra a mudança na hora, com quadro-chave para quem assiste.
                                fresh = latest.is_some();
                                fk.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                    if hidden {
                        // Sem capturar: só reenvia o quadro preto (a cada 1 s, abaixo).
                        watch_since = Instant::now();
                        std::thread::sleep(Duration::from_millis(16));
                    }
                    if let (Some(_), false, false) = (window_id, fell_back, hidden) {
                        let no_frames = latest.is_none() && watch_since.elapsed() >= NO_FRAME_FALLBACK;
                        let only_black = black_now && watch_since.elapsed() >= BLACK_FALLBACK;
                        if no_frames || only_black {
                            match MonitorCapturer::new() {
                                Ok(m) => {
                                    cap = Box::new(m);
                                    fell_back = true;
                                    latest = None;
                                    fresh = false;
                                    errors = 0;
                                    base_warning = "Esta janela não entrega imagem (comum em jogos em tela cheia exclusiva). \
                                         Transmitindo a tela inteira no lugar. Fechar o jogo encerra a transmissão; \
                                         minimizar ou trocar de janela deixa a tela preta para quem assiste."
                                        .into();
                                    up(MediaUpdate::Warning(base_warning.clone()));
                                    // Já confere o primeiro plano: a tela inteira não pode vazar nada.
                                    last_poll = Instant::now() - WINDOW_POLL;
                                    continue;
                                }
                                Err(e) => {
                                    if !stop.swap(true, Ordering::Relaxed) {
                                        up(MediaUpdate::Failed(format!("A janela não entrega imagem e a tela inteira também falhou: {e}")));
                                    }
                                    return;
                                }
                            }
                        }
                    }
                    // (v0.5.4) A largura máxima pode cair durante a transmissão (celular pediu).
                    let scale = capture_scale(cap.source_width(), max_width.load(Ordering::Relaxed));
                    let wait = min_gap.saturating_sub(last_sent.elapsed()).as_millis().max(1) as u32;
                    let captured = if hidden { Ok(None) } else { cap.next_frame(wait.min(16), scale, &mut buf) };
                    match captured {
                        Ok(Some((w, h))) if w > 0 && h > 0 => {
                            let black = super::convert::is_black_nv12(&buf, w, h);
                            // Imagem útil chegou: reinicia a contagem da espera.
                            if !black {
                                watch_since = Instant::now();
                            }
                            black_now = black;
                            latest = Some((std::mem::take(&mut buf), w, h));
                            fresh = true;
                            if errors >= CAPTURE_WARN_AFTER {
                                up(MediaUpdate::Warning(base_warning.clone())); // voltou: apaga o aviso passageiro
                            }
                            errors = 0;
                        }
                        Ok(_) => {}
                        Err(e) => {
                            errors += 1;
                            // (v0.4.3) A tela inteira tolera até ~60 s de erros: trocar o modo de vídeo
                            // (jogo abrindo em tela cheia, UAC, bloqueio) derrubava a transmissão
                            // em 5 s para todos. Uma janela fechada continua encerrando na hora.
                            let limit = if window_id.is_some() && !fell_back { 50 } else { MONITOR_MAX_ERRORS };
                            if errors == CAPTURE_WARN_AFTER {
                                up(MediaUpdate::Warning(
                                    "A captura da tela foi interrompida (mudança de vídeo ou tela bloqueada). Tentando recuperar…".into(),
                                ));
                            }
                            if errors > limit || cap.closed() {
                                if !stop.swap(true, Ordering::Relaxed) {
                                    up(MediaUpdate::Failed(e));
                                }
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                    // Imagem parada (ou janela minimizada): reenvia o último quadro a cada
                    // 1 s ou quando alguém pediu quadro-chave (amigo novo entrando).
                    let resend =
                        latest.is_some() && (last_sent.elapsed() >= Duration::from_secs(1) || fk.load(Ordering::Relaxed));
                    if (fresh || resend) && last_sent.elapsed() >= min_gap {
                        if let Some((data, w, h)) = &latest {
                            let frame =
                                RawFrame { data: data.clone(), width: *w, height: *h, time: (t0.elapsed().as_nanos() / 100) as i64 };
                            // (v0.5.4) Codificador ocupado: o quadro novo substitui o que ainda
                            // esperava (antes o novo era descartado e o velho, codificado).
                            if frames_tx.put(frame).is_err() {
                                return;
                            }
                            last_sent = Instant::now();
                            fresh = false;
                        }
                    }
                }
                });
                // Sem captura, o codificador para de esperar quadros.
                frames_tx.close();
                if let Err(e) = outcome {
                    if !stop.swap(true, Ordering::Relaxed) {
                        up2(MediaUpdate::Failed(e));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
    }
    match opened_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            m.stop();
            return Err("A captura não respondeu a tempo.".into());
        }
    }

    // Áudio: loopback (do PC inteiro ou de um app, v0.6.0) -> quadros de 10 ms -> Opus -> RTP.
    let (stop, audio, blank) = (m.stop.clone(), m.audio.clone(), m.blank.clone());
    let plan = m.audio_plan();
    let taps = m.taps.clone();
    std::thread::Builder::new()
        .name("pta-audio".into())
        .spawn(move || {
            let mut enc = match OpusEncoder::new(params.audio_bitrate) {
                Ok(e) => e,
                Err(e) => return up(MediaUpdate::Warning(e)),
            };
            let mut pacer = AudioPacer::new(Instant::now());
            let mut packet = [0u8; MAX_PACKET];
            let note = up.clone();
            let r = guarded("o áudio", || {
                super::audio_win::run(
                    &stop,
                    plan,
                    |pcm| {
                        pacer.push(pcm);
                        while let Some(mut chunk) = pacer.pop(Instant::now()) {
                            // (v0.4.4) Janela escondida: silêncio no lugar do som do PC. Os pacotes
                            // continuam saindo (o Opus manda silêncio quase sem banda), então o som
                            // volta sincronizado com a imagem.
                            if blank.load(Ordering::Relaxed) {
                                chunk.fill(0.0);
                            }
                            taps.publish_pcm(&chunk);
                            if let Ok(n) = enc.encode(&chunk, &mut packet) {
                                let sample =
                                    Sample { data: packet[..n].to_vec().into(), duration: Duration::from_millis(FRAME_MS), ..Default::default() };
                                let _ = rt.block_on(audio.write_sample(&sample));
                            }
                        }
                    },
                    |text| note(MediaUpdate::Audio(text)),
                )
            })
            .and_then(|r| r);
            if let Err(e) = r {
                up(MediaUpdate::Audio(format!("Transmitindo sem som: {e}")));
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(not(windows))]
fn start_impl(m: &MediaPipeline, _: CaptureSource, _: tokio::runtime::Handle, _: MediaUpdateFn) -> Result<(), String> {
    m.stop();
    Err("A transmissão de tela só funciona no Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_internet_friend_lowers_the_quality_for_everyone() {
        assert_eq!(SendParams::for_routes([LinkKind::Lan, LinkKind::Lan]), SendParams::for_route(LinkKind::Lan));
        assert_eq!(SendParams::for_routes([LinkKind::Lan, LinkKind::Internet]), SendParams::for_route(LinkKind::Internet));
        assert_eq!(SendParams::for_routes([]), SendParams::for_route(LinkKind::Lan));
    }

    /// (v0.4.4) Quando quem assiste deve ver tela preta e ouvir silêncio.
    #[cfg(windows)]
    #[test]
    fn minimized_window_always_blanks_and_background_only_after_full_screen_swap() {
        use crate::stream::wgc_win::WindowState::*;
        for fell_back in [false, true] {
            assert!(hides_stream(Minimized, fell_back), "minimizada: sempre preto");
            assert!(!hides_stream(Foreground, fell_back), "em primeiro plano: imagem normal");
        }
        // Captura de janela normal: a janela atrás de outra continua aparecendo sozinha.
        assert!(!hides_stream(Background, false));
        // Trocada pela tela inteira: atrás de outra, a tela inteira mostraria outra coisa.
        assert!(hides_stream(Background, true));
    }

    /// (v0.5.4) Latência: vídeo e som em grupos diferentes (sem lip sync segurando a imagem).
    #[test]
    fn video_and_audio_use_separate_stream_groups() {
        use webrtc::track::track_local::TrackLocal;
        let m = MediaPipeline::new(SendParams::for_route(LinkKind::Lan));
        assert_eq!(m.video.stream_id(), VIDEO_STREAM_ID);
        assert_eq!(m.audio.stream_id(), AUDIO_STREAM_ID);
        assert_ne!(VIDEO_STREAM_ID, AUDIO_STREAM_ID);
    }

    /// (v0.5.4) Quem assiste só consegue **baixar** a resolução, nunca subir acima da rota.
    #[test]
    fn requested_max_width_never_exceeds_the_route_and_drives_the_scale() {
        let lan = SendParams::for_route(LinkKind::Lan);
        let m = MediaPipeline::new(lan);
        assert_eq!(m.max_width(), lan.max_width);
        m.set_max_width(99_999);
        assert_eq!(m.max_width(), lan.max_width);
        m.set_max_width(1280);
        assert_eq!(m.max_width(), 1280);
        assert_eq!(capture_scale(2560, m.max_width()), 2);
        assert_eq!(capture_scale(1280, m.max_width()), 1);
        assert_eq!(capture_scale(3840, 0), 2, "largura zero nunca trava a conta");
    }

    #[test]
    fn vbv_holds_a_few_frames_so_keyframes_do_not_burst() {
        assert_eq!(vbv_bits(20_000_000, 60), 20_000_000 / 60 * VBV_FRAMES);
        assert_eq!(vbv_bits(8_000_000, 0), 8_000_000 * VBV_FRAMES, "fps zero não divide por zero");
        assert!(vbv_bits(20_000_000, 60) < 20_000_000 / 10, "bem menos que 100 ms de vídeo");
    }

    #[test]
    fn capture_source_json_matches_the_frontend() {
        assert_eq!(serde_json::from_str::<CaptureSource>(r#"{"kind":"monitor"}"#).unwrap(), CaptureSource::Monitor);
        assert_eq!(serde_json::from_str::<CaptureSource>(r#"{"kind":"window","id":1234}"#).unwrap(), CaptureSource::Window { id: 1234 });
        assert!(serde_json::from_str::<CaptureSource>(r#"{"kind":"process","id":1}"#).is_err());
        // (v0.5.5) A tela do celular.
        assert_eq!(serde_json::from_str::<CaptureSource>(r#"{"kind":"device"}"#).unwrap(), CaptureSource::Device);
    }
}
