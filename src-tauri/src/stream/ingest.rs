//! (v0.5.5) Entrada de mídia **já codificada** vinda do código nativo do celular.
//!
//! No Windows o app captura (Windows Graphics Capture) e codifica (Media Foundation) por conta
//! própria. No celular a captura e a codificação são do sistema, e este módulo recebe o
//! resultado e o entrega às mesmas trilhas WebRTC (`MediaPipeline::video` e `audio`), então
//! tudo o que vem depois (uma conexão por amigo, taxa automática, quadro-chave sob pedido,
//! canal "input") é o mesmo código do Desktop.
//!
//! ```text
//! Android  MediaProjection -> VirtualDisplay -> MediaCodec (H.264, hardware) --JNI--+
//!          AudioPlaybackCapture -> AudioRecord (PCM 48 kHz estéreo) --------JNI-----+--> ingest::video / audio_pcm
//! iOS      ReplayKit Broadcast Upload Extension -> VideoToolbox (H.264) + PCM ------+     (soquete local, `serve`)
//!                                                                                   v
//!                                                         MediaPipeline -> RTP -> ViewerConn (WebRTC) -> PC / TV
//! ```
//!
//! ## Contrato com o código nativo
//!
//! **Vídeo:** um *access unit* H.264 em **Annex B** (começa com `00 00 01` ou `00 00 00 01`) por
//! chamada. Todo quadro-chave leva o SPS e o PPS na frente (o MediaCodec entrega essas
//! informações num buffer à parte, `BUFFER_FLAG_CODEC_CONFIG`: o lado nativo guarda e
//! prefixa). Perfil Baseline/Constrained Baseline, sem B-frames, para o decodificador do
//! receptor não esperar quadros futuros (baixa latência). `pts_us` em microssegundos.
//!
//! **Áudio:** PCM s16le, estéreo, 48 kHz, em pedaços de qualquer tamanho. O Rust agrupa em
//! quadros de 10 ms e codifica em Opus (`opus.rs`), o mesmo que o Desktop usa.
//!
//! **Controle (Rust -> nativo):** `control()` devolve um inteiro de 64 bits (`pack_control`) que
//! o nativo consulta a cada ~250 ms: transmissão ativa, pedido de quadro-chave, taxa de vídeo e
//! largura máxima. Quando `ativa` vira falso, o nativo para a captura e o serviço.
//!
//! ## Soquete local (iOS)
//!
//! A extensão de transmissão do iOS é outro processo, com pouca memória: ela só captura e
//! codifica, e entrega os quadros ao app por um soquete em `127.0.0.1` (`serve`). O soquete
//! é aberto numa porta aleatória e exige um token aleatório já no primeiro quadro (`HELLO`),
//! porque qualquer app do aparelho consegue conectar em `127.0.0.1`. Formato dos quadros:
//!
//! | Bytes | Campo                                                              |
//! |-------|--------------------------------------------------------------------|
//! | 0..4  | `PTAM`                                                             |
//! | 4     | tipo: 1 vídeo, 2 áudio PCM, 3 HELLO (token), 4 controle, 5 info    |
//! | 5     | flags: bit 0 = quadro-chave (vídeo)                                |
//! | 6..14 | `pts_us` (i64, little-endian)                                      |
//! | 14..18| tamanho do conteúdo (u32, little-endian, no máximo `MAX_PAYLOAD`)  |
//!
//! `info` (5): largura u32, altura u32 (little-endian). `controle` (4): o valor de
//! `pack_control` em 8 bytes, enviado ao nativo só quando muda.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use webrtc::media::Sample;

use super::congestion::KeyframeGate;
use super::media::{MediaPipeline, MediaUpdate, MediaUpdateFn};
use super::opus::{OpusEncoder, CHANNELS, FRAME_MS, FRAME_SAMPLES, MAX_PACKET};

pub const MAGIC: [u8; 4] = *b"PTAM";
pub const HEADER_LEN: usize = 18;
/// Maior conteúdo aceito num quadro (um quadro-chave H.264 em 1080p cabe com folga).
pub const MAX_PAYLOAD: usize = 4 * 1024 * 1024;
/// Quadros esperando para sair pela rede. Cheio = rede mais lenta que a captura.
const QUEUE: usize = 64;
/// Prazo para o HELLO correto depois de conectar ao soquete local.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// De quanto em quanto tempo o soquete confere se o controle mudou.
const CONTROL_TICK: Duration = Duration::from_millis(250);
/// Duração padrão de um quadro quando não há quadro anterior (60 quadros por segundo).
const DEFAULT_FRAME_US: i64 = 16_667;

pub mod kind {
    pub const VIDEO: u8 = 1;
    pub const AUDIO_PCM: u8 = 2;
    pub const HELLO: u8 = 3;
    pub const CONTROL: u8 = 4;
    pub const INFO: u8 = 5;
}
pub const FLAG_KEY: u8 = 0x01;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum IngestError {
    #[error("quadro com assinatura inválida")]
    BadMagic,
    #[error("quadro grande demais ({0} bytes)")]
    TooBig(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: u8,
    pub flags: u8,
    pub pts_us: i64,
    pub payload: Vec<u8>,
}

pub fn encode_frame(kind: u8, flags: u8, pts_us: i64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&MAGIC);
    out.push(kind);
    out.push(flags);
    out.extend_from_slice(&pts_us.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// Reconstrói quadros a partir de um fluxo de bytes (o TCP não preserva as fronteiras).
#[derive(Default)]
pub struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// O próximo quadro completo, `Ok(None)` se ainda faltam bytes. Um erro é definitivo:
    /// o fluxo está fora de sincronia e a conexão deve ser fechada.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, IngestError> {
        if self.buf.len() < HEADER_LEN {
            return Ok(None);
        }
        if self.buf[..4] != MAGIC {
            return Err(IngestError::BadMagic);
        }
        let len = u32::from_le_bytes([self.buf[14], self.buf[15], self.buf[16], self.buf[17]]) as usize;
        if len > MAX_PAYLOAD {
            return Err(IngestError::TooBig(len));
        }
        if self.buf.len() < HEADER_LEN + len {
            return Ok(None);
        }
        let pts_us = i64::from_le_bytes(self.buf[6..14].try_into().expect("8 bytes"));
        let frame = Frame { kind: self.buf[4], flags: self.buf[5], pts_us, payload: self.buf[HEADER_LEN..HEADER_LEN + len].to_vec() };
        self.buf.drain(..HEADER_LEN + len);
        Ok(Some(frame))
    }
}

// ---------------------------------------------------------------------------
// Controle (Rust -> nativo)
// ---------------------------------------------------------------------------

/// O que o código nativo precisa saber a cada ~250 ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Control {
    /// Há uma transmissão esperando mídia. Falso = parar a captura.
    pub active: bool,
    /// Um amigo entrou ou perdeu pacotes: o próximo quadro deve ser um quadro-chave.
    pub force_key: bool,
    /// Taxa de vídeo pedida, em bit/s (arredondada para kbit/s).
    pub bitrate: u32,
    /// Largura máxima da imagem, em pixels.
    pub max_width: u32,
}

/// Empacota em 64 bits: bit 0 ativa, bit 1 quadro-chave, bits 2..28 kbit/s, bits 28..44 largura.
pub fn pack_control(c: Control) -> i64 {
    let kbps = u64::from((c.bitrate / 1000).min((1 << 26) - 1));
    let width = u64::from(c.max_width.min(0xFFFF));
    (u64::from(c.active) | (u64::from(c.force_key) << 1) | (kbps << 2) | (width << 28)) as i64
}

pub fn unpack_control(v: i64) -> Control {
    let v = v as u64;
    Control {
        active: v & 1 != 0,
        force_key: v & 2 != 0,
        bitrate: (((v >> 2) & ((1 << 26) - 1)) as u32) * 1000,
        max_width: ((v >> 28) & 0xFFFF) as u32,
    }
}

// ---------------------------------------------------------------------------
// Transmissão ativa
// ---------------------------------------------------------------------------

enum Item {
    Video(Vec<u8>, Duration),
    Audio(Vec<u8>),
}

struct AudioState {
    enc: OpusEncoder,
    /// PCM f32 intercalado esperando completar 10 ms.
    pcm: Vec<f32>,
    /// Sobra de um número ímpar de bytes entre duas chamadas.
    odd: Option<u8>,
}

struct Active {
    media: Arc<MediaPipeline>,
    up: MediaUpdateFn,
    tx: SyncSender<Item>,
    audio: Mutex<Option<AudioState>>,
    /// (largura, altura) informadas pelo nativo.
    size: Mutex<(u32, u32)>,
    announced: AtomicBool,
    last_pts: AtomicI64,
    /// Só quadros-chave são aceitos até o primeiro chegar (ou depois de uma perda na fila).
    need_key: AtomicBool,
    /// No máximo um quadro-chave pedido a cada 500 ms, como no Desktop. Sem isto, os pedidos de
    /// quem assiste viravam vários quadros-chave por segundo e a imagem "piscava" (cada um
    /// gasta boa parte da taxa e derruba a qualidade dos quadros seguintes).
    keyframes: Mutex<KeyframeGate>,
}

static ACTIVE: Mutex<Option<Arc<Active>>> = Mutex::new(None);

fn active() -> Option<Arc<Active>> {
    ACTIVE.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Começa a receber mídia para `media`. Chamado por `MediaPipeline::start` com a fonte `Device`.
pub fn begin(media: Arc<MediaPipeline>, rt: tokio::runtime::Handle, up: MediaUpdateFn) -> Result<(), String> {
    let (tx, rx) = sync_channel::<Item>(QUEUE);
    let audio = OpusEncoder::new(media.audio_bitrate()).map(|enc| AudioState { enc, pcm: Vec::new(), odd: None });
    let audio = match audio {
        Ok(a) => Some(a),
        Err(e) => {
            // Sem Opus a imagem continua; só o som some.
            up(MediaUpdate::Warning(format!("Transmitindo sem som: {e}")));
            None
        }
    };
    let state = Arc::new(Active {
        media: media.clone(),
        up,
        tx,
        audio: Mutex::new(audio),
        size: Mutex::new((0, 0)),
        announced: AtomicBool::new(false),
        last_pts: AtomicI64::new(i64::MIN),
        need_key: AtomicBool::new(true), keyframes: Mutex::new(KeyframeGate::default()),
    });
    spawn_writer(rx, media, rt)?;
    // A transmissão anterior (se sobrou alguma) para aqui: o `tx` antigo some e a thread dela acaba.
    *ACTIVE.lock().unwrap_or_else(|p| p.into_inner()) = Some(state);
    Ok(())
}

/// Thread que escreve as amostras nas trilhas, em ordem. `write_sample` é assíncrona, e as
/// chamadas nativas vêm de threads que não são do tokio.
fn spawn_writer(rx: Receiver<Item>, media: Arc<MediaPipeline>, rt: tokio::runtime::Handle) -> Result<(), String> {
    std::thread::Builder::new()
        .name("pta-ingest".into())
        .spawn(move || {
            while let Ok(item) = rx.recv() {
                match item {
                    Item::Video(data, duration) => {
                        let _ = rt.block_on(media.video.write_sample(&Sample { data: data.into(), duration, ..Default::default() }));
                    }
                    Item::Audio(data) => {
                        let sample = Sample { data: data.into(), duration: Duration::from_millis(FRAME_MS), ..Default::default() };
                        let _ = rt.block_on(media.audio.write_sample(&sample));
                    }
                }
            }
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Encerra a recepção (fim da transmissão). O nativo percebe por `control().active == false`.
pub fn end() {
    *ACTIVE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// O nativo informa o tamanho da imagem codificada (antes do primeiro quadro).
pub fn info(width: u32, height: u32) {
    if let Some(a) = active() {
        *a.size.lock().unwrap_or_else(|p| p.into_inner()) = (width, height);
    }
}

/// O nativo não consegue mais capturar (permissão retirada, serviço encerrado pelo sistema).
pub fn failed(reason: &str) {
    if let Some(a) = active() {
        (a.up)(MediaUpdate::Failed(reason.chars().take(200).collect()));
    }
    end();
}

/// Há um início de código Annex B (`00 00 01` ou `00 00 00 01`)?
pub fn is_annex_b(data: &[u8]) -> bool {
    data.starts_with(&[0, 0, 1]) || data.starts_with(&[0, 0, 0, 1])
}

/// Um quadro de vídeo codificado. Devolve `false` se foi descartado.
pub fn video(data: &[u8], pts_us: i64, key: bool) -> bool {
    let Some(a) = active() else { return false };
    if a.media.is_stopped() {
        end();
        return false;
    }
    if data.is_empty() || data.len() > MAX_PAYLOAD || !is_annex_b(data) {
        return false;
    }
    // O decodificador só começa num quadro-chave.
    if a.need_key.load(Ordering::Relaxed) {
        if !key {
            a.media.request_keyframe();
            return false;
        }
        a.need_key.store(false, Ordering::Relaxed);
    }
    if key {
        // Quadro-chave do próprio codificador (início, GOP): conta para o limite também.
        a.keyframes.lock().unwrap_or_else(|p| p.into_inner()).mark(std::time::Instant::now());
    }
    let prev = a.last_pts.swap(pts_us, Ordering::Relaxed);
    let gap = if prev == i64::MIN { DEFAULT_FRAME_US } else { pts_us.saturating_sub(prev) };
    let duration = Duration::from_micros(gap.clamp(1_000, 100_000) as u64);
    if !a.announced.swap(true, Ordering::Relaxed) {
        let (width, height) = *a.size.lock().unwrap_or_else(|p| p.into_inner());
        (a.up)(MediaUpdate::Live { encoder: encoder_name().into(), hardware: true, width, height });
    }
    match a.tx.try_send(Item::Video(data.to_vec(), duration)) {
        Ok(()) => {
            // (v0.6.0) A TV pela rota MSE recebe o mesmo quadro.
            a.media.taps.publish_video(data, duration, key);
            true
        }
        Err(TrySendError::Full(_)) => {
            // A rede não acompanha: descartar um quadro quebra os seguintes até o próximo quadro-chave.
            a.need_key.store(true, Ordering::Relaxed);
            a.media.request_keyframe();
            false
        }
        Err(TrySendError::Disconnected(_)) => false,
    }
}

fn encoder_name() -> &'static str {
    if cfg!(target_os = "ios") {
        "VideoToolbox H.264"
    } else {
        "MediaCodec H.264"
    }
}

/// PCM s16le estéreo 48 kHz, em pedaços de qualquer tamanho.
pub fn audio_pcm(bytes: &[u8]) -> bool {
    let Some(a) = active() else { return false };
    let mut guard = a.audio.lock().unwrap_or_else(|p| p.into_inner());
    let Some(st) = guard.as_mut() else { return false };
    // Um byte solto de uma chamada anterior completa a primeira amostra desta.
    let mut data = bytes;
    let joined;
    if let Some(odd) = st.odd.take() {
        let mut v = Vec::with_capacity(bytes.len() + 1);
        v.push(odd);
        v.extend_from_slice(bytes);
        joined = v;
        data = &joined;
    }
    let even = data.len() & !1;
    if even < data.len() {
        st.odd = Some(data[even]);
    }
    st.pcm.extend(data[..even].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0));
    // Se a rede travar, o som não pode crescer sem limite na memória: guarda no máximo ~1 s.
    let cap = FRAME_SAMPLES * CHANNELS * 100;
    if st.pcm.len() > cap {
        let drop = st.pcm.len() - cap;
        st.pcm.drain(..drop - drop % (FRAME_SAMPLES * CHANNELS));
    }
    let frame = FRAME_SAMPLES * CHANNELS;
    let mut sent = true;
    while st.pcm.len() >= frame {
        let mut packet = [0u8; MAX_PACKET];
        let chunk: Vec<f32> = st.pcm.drain(..frame).collect();
        a.media.taps.publish_pcm(&chunk);
        if let Ok(n) = st.enc.encode(&chunk, &mut packet) {
            // Fila cheia: o pacote de áudio é descartado (imagem e som seguem em tempo real).
            sent &= a.tx.try_send(Item::Audio(packet[..n].to_vec())).is_ok();
        }
    }
    sent
}

/// Estado pedido ao nativo. O pedido de quadro-chave é consumido (vale uma vez).
pub fn control() -> Control {
    let Some(a) = active() else { return Control::default() };
    if a.media.is_stopped() {
        end();
        return Control::default();
    }
    let wanted = a.media.take_keyframe_request();
    let force_key = a.keyframes.lock().unwrap_or_else(|p| p.into_inner()).allow(wanted, std::time::Instant::now());
    if wanted && !force_key {
        // Cedo demais: o pedido fica para a próxima consulta (nenhum pedido se perde).
        a.media.request_keyframe();
    }
    Control {
        active: true,
        force_key,
        bitrate: a.media.video_bitrate(),
        max_width: a.media.max_width(),
    }
}

// ---------------------------------------------------------------------------
// Soquete local (iOS)
// ---------------------------------------------------------------------------

/// Comparação em tempo constante (o token não vaza pelo tempo de resposta).
fn token_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn dispatch(f: &Frame) {
    match f.kind {
        kind::VIDEO => {
            video(&f.payload, f.pts_us, f.flags & FLAG_KEY != 0);
        }
        kind::AUDIO_PCM => {
            audio_pcm(&f.payload);
        }
        kind::INFO if f.payload.len() == 8 => {
            let w = u32::from_le_bytes(f.payload[0..4].try_into().expect("4 bytes"));
            let h = u32::from_le_bytes(f.payload[4..8].try_into().expect("4 bytes"));
            info(w, h);
        }
        _ => {}
    }
}

/// Abre o soquete em `127.0.0.1` numa porta aleatória e devolve a porta. Aceita uma conexão
/// por vez; uma conexão nova (a extensão reiniciou) substitui a anterior.
pub async fn serve(token: String) -> std::io::Result<(u16, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let task = tokio::spawn(async move {
        let mut current: Option<tokio::task::JoinHandle<()>> = None;
        while let Ok((stream, _)) = listener.accept().await {
            if let Some(old) = current.take() {
                old.abort();
            }
            let token = token.clone();
            current = Some(tokio::spawn(async move {
                let _ = handle(stream, token.as_bytes()).await;
            }));
        }
    });
    Ok((port, task))
}

async fn handle(mut stream: TcpStream, token: &[u8]) -> std::io::Result<()> {
    let _ = stream.set_nodelay(true);
    let mut reader = FrameReader::default();
    let mut buf = vec![0u8; 64 * 1024];
    let mut authed = false;
    let hello_deadline = tokio::time::Instant::now() + HELLO_TIMEOUT;
    let mut tick = tokio::time::interval(CONTROL_TICK);
    let mut last_sent: Option<i64> = None;
    loop {
        tokio::select! {
            read = stream.read(&mut buf) => {
                let n = read?;
                if n == 0 {
                    return Ok(());
                }
                reader.push(&buf[..n]);
                loop {
                    let frame = match reader.next_frame() {
                        Ok(Some(f)) => f,
                        Ok(None) => break,
                        Err(_) => return Ok(()),
                    };
                    if !authed {
                        // O primeiro quadro precisa ser o HELLO com o token certo.
                        if frame.kind != kind::HELLO || !token_eq(&frame.payload, token) {
                            return Ok(());
                        }
                        authed = true;
                        continue;
                    }
                    dispatch(&frame);
                }
            }
            _ = tick.tick() => {
                if !authed {
                    if tokio::time::Instant::now() >= hello_deadline {
                        return Ok(());
                    }
                    continue;
                }
                let c = pack_control(control());
                // O pedido de quadro-chave (bit 1) é um evento: só vai quando aparece.
                let changed = last_sent.map_or(true, |l| (l & !2) != (c & !2));
                if changed || c & 2 != 0 {
                    stream.write_all(&encode_frame(kind::CONTROL, 0, 0, &c.to_le_bytes())).await?;
                    last_sent = Some(c);
                }
            }
        }
    }
}

/// Onde a extensão de transmissão do iOS se conecta: porta e token do soquete local.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
}

static ENDPOINT: tokio::sync::Mutex<Option<Endpoint>> = tokio::sync::Mutex::const_new(None);

/// Abre o soquete local uma vez (e devolve sempre o mesmo endereço e token enquanto o app viver).
/// A interface entrega o resultado à extensão do iOS pelo App Group (`ControllerPlugin.swift`).
pub async fn start_endpoint() -> Result<Endpoint, String> {
    use rand::RngCore;
    let mut guard = ENDPOINT.lock().await;
    if let Some(e) = guard.as_ref() {
        return Ok(e.clone());
    }
    let mut raw = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    let token = hex::encode(raw);
    let (port, _task) = serve(token.clone()).await.map_err(|e| format!("Falha ao abrir o canal da transmissão: {e}"))?;
    let endpoint = Endpoint { port, token };
    *guard = Some(endpoint.clone());
    Ok(endpoint)
}

/// (iOS) Porta e token para a extensão de transmissão. Nos outros sistemas não há extensão.
#[tauri::command]
pub async fn capture_endpoint() -> Result<Endpoint, String> {
    if !cfg!(target_os = "ios") {
        return Err("O canal local de captura só existe no iOS.".into());
    }
    start_endpoint().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::LinkKind;
    use crate::stream::media::SendParams;

    #[test]
    fn the_endpoint_is_created_once_with_a_random_token() {
        let rt = rt();
        let a = rt.block_on(start_endpoint()).unwrap();
        let b = rt.block_on(start_endpoint()).unwrap();
        assert_eq!(a, b, "mesmo endereço e token");
        assert_eq!(a.token.len(), 32);
        assert!(a.port > 0);
    }

    /// A transmissão ativa é global: os testes que a usam não podem rodar ao mesmo tempo.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn annex_b(key: bool) -> Vec<u8> {
        let mut v = vec![0, 0, 0, 1, if key { 0x65 } else { 0x41 }];
        v.extend_from_slice(&[0xAB; 32]);
        v
    }

    fn pipeline() -> Arc<MediaPipeline> {
        MediaPipeline::new(SendParams::for_route(LinkKind::Lan))
    }

    fn up_log() -> (MediaUpdateFn, Arc<Mutex<Vec<MediaUpdate>>>) {
        let log: Arc<Mutex<Vec<MediaUpdate>>> = Default::default();
        let l = log.clone();
        (Arc::new(move |u| l.lock().unwrap().push(u)), log)
    }

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap()
    }

    #[test]
    fn frames_survive_arbitrary_tcp_chunking() {
        let a = encode_frame(kind::VIDEO, FLAG_KEY, 1234, &[1, 2, 3, 4, 5]);
        let b = encode_frame(kind::AUDIO_PCM, 0, -7, &[9; 100]);
        let all: Vec<u8> = a.iter().chain(&b).copied().collect();
        let mut r = FrameReader::default();
        let mut got = Vec::new();
        for byte in all.chunks(3) {
            r.push(byte);
            while let Some(f) = r.next_frame().unwrap() {
                got.push(f);
            }
        }
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].kind, got[0].flags, got[0].pts_us, got[0].payload.clone()), (kind::VIDEO, FLAG_KEY, 1234, vec![1, 2, 3, 4, 5]));
        assert_eq!((got[1].kind, got[1].pts_us, got[1].payload.len()), (kind::AUDIO_PCM, -7, 100));
    }

    #[test]
    fn a_bad_signature_or_a_huge_length_closes_the_stream() {
        let mut r = FrameReader::default();
        r.push(&[b'X'; HEADER_LEN]);
        assert_eq!(r.next_frame(), Err(IngestError::BadMagic));
        let mut r = FrameReader::default();
        let mut h = encode_frame(kind::VIDEO, 0, 0, &[]);
        h[14..18].copy_from_slice(&((MAX_PAYLOAD as u32) + 1).to_le_bytes());
        r.push(&h);
        assert_eq!(r.next_frame(), Err(IngestError::TooBig(MAX_PAYLOAD + 1)));
        // Cabeçalho incompleto só espera.
        let mut r = FrameReader::default();
        r.push(&MAGIC);
        assert_eq!(r.next_frame(), Ok(None));
    }

    #[test]
    fn control_round_trips_through_64_bits() {
        let c = Control { active: true, force_key: true, bitrate: 20_000_000, max_width: 2560 };
        assert_eq!(unpack_control(pack_control(c)), c);
        let idle = Control::default();
        assert_eq!(unpack_control(pack_control(idle)), idle);
        // Valores acima do campo são limitados, nunca vazam para os outros campos.
        let big = unpack_control(pack_control(Control { active: false, force_key: false, bitrate: u32::MAX, max_width: u32::MAX }));
        assert!(!big.active && !big.force_key);
        assert_eq!(big.max_width, 0xFFFF);
    }

    #[test]
    fn annex_b_detection() {
        assert!(is_annex_b(&[0, 0, 1, 0x65]));
        assert!(is_annex_b(&[0, 0, 0, 1, 0x65]));
        assert!(!is_annex_b(&[0, 0, 2, 1]));
        assert!(!is_annex_b(&[]));
        // Formato AVCC (tamanho na frente) não serve para o RTP.
        assert!(!is_annex_b(&[0, 0, 0, 32, 0x65]));
    }

    #[test]
    fn nothing_is_accepted_without_an_active_broadcast() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        end();
        assert!(!video(&annex_b(true), 0, true));
        assert!(!audio_pcm(&[0; 3840]));
        assert_eq!(control(), Control::default());
    }

    #[test]
    fn video_waits_for_a_keyframe_announces_live_once_and_rejects_garbage() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let rt = rt();
        let media = pipeline();
        let (up, log) = up_log();
        begin(media.clone(), rt.handle().clone(), up).unwrap();
        info(1280, 720);
        assert!(!video(&annex_b(false), 0, false), "quadro P antes do primeiro quadro-chave");
        assert!(media.take_keyframe_request(), "e pede um quadro-chave");
        assert!(!video(b"\x00\x00\x00\x20garbage", 1, true), "não é Annex B");
        assert!(!video(&[], 1, true));
        assert!(video(&annex_b(true), 16_000, true));
        assert!(video(&annex_b(false), 32_000, false));
        let live: Vec<_> = log.lock().unwrap().iter().filter(|u| matches!(u, MediaUpdate::Live { .. })).cloned().collect();
        assert_eq!(live.len(), 1, "\"ao vivo\" só uma vez");
        assert_eq!(live[0], MediaUpdate::Live { encoder: encoder_name().into(), hardware: true, width: 1280, height: 720 });
        end();
    }

    #[test]
    fn a_full_queue_drops_frames_and_asks_for_a_new_keyframe() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        // Sem thread consumindo: monta o estado à mão com uma fila de 1.
        let media = pipeline();
        let (tx, _rx) = sync_channel::<Item>(1);
        let (up, _log) = up_log();
        let state = Arc::new(Active {
            media: media.clone(),
            up,
            tx,
            audio: Mutex::new(None),
            size: Mutex::new((0, 0)),
            announced: AtomicBool::new(true),
            last_pts: AtomicI64::new(i64::MIN),
            need_key: AtomicBool::new(false), keyframes: Mutex::new(KeyframeGate::default()),
        });
        *ACTIVE.lock().unwrap() = Some(state.clone());
        assert!(video(&annex_b(true), 0, true));
        assert!(!video(&annex_b(false), 16_000, false), "fila cheia");
        assert!(media.take_keyframe_request());
        assert!(state.need_key.load(Ordering::Relaxed));
        assert!(!video(&annex_b(false), 32_000, false), "P descartado até um quadro-chave");
        end();
    }

    #[test]
    fn pcm_is_regrouped_into_10ms_opus_packets_across_odd_chunks() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let rt = rt();
        let media = pipeline();
        let (up, _log) = up_log();
        begin(media, rt.handle().clone(), up).unwrap();
        // 20 ms de um tom, entregues em pedaços ímpares (7 bytes): nenhuma amostra se perde.
        let pcm: Vec<u8> = (0..FRAME_SAMPLES * 2)
            .flat_map(|i| (((i as f32 * 0.05).sin() * 12000.0) as i16).to_le_bytes())
            .collect();
        for chunk in pcm.chunks(7) {
            assert!(audio_pcm(chunk));
        }
        let a = active().unwrap();
        let st = a.audio.lock().unwrap();
        let st = st.as_ref().unwrap();
        // 20 ms entregues = 2 pacotes de 10 ms enviados e nada sobrando.
        assert!(st.pcm.is_empty() && st.odd.is_none());
        end();
    }

    #[test]
    fn control_reports_inactive_after_the_broadcast_stops() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let rt = rt();
        let media = pipeline();
        let (up, _log) = up_log();
        begin(media.clone(), rt.handle().clone(), up).unwrap();
        let c = control();
        assert!(c.active && c.force_key, "a transmissão começa pedindo um quadro-chave");
        assert!(!control().force_key, "o pedido vale uma vez");
        assert_eq!(c.bitrate, media.video_bitrate());
        media.stop();
        assert!(!control().active);
        assert!(active().is_none(), "e a transmissão foi liberada");
    }

    /// A imagem piscava: pedidos de quadro-chave em sequência viravam vários por segundo.
    #[test]
    fn keyframe_requests_are_limited_to_one_every_500ms_without_being_lost() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let rt = rt();
        let media = pipeline();
        let (up, _log) = up_log();
        begin(media.clone(), rt.handle().clone(), up).unwrap();
        assert!(control().force_key, "o primeiro pedido passa");
        media.request_keyframe();
        assert!(!control().force_key, "logo depois: segura");
        media.request_keyframe();
        assert!(!control().force_key);
        // O pedido continua pendente e sai quando o intervalo passa.
        std::thread::sleep(crate::stream::congestion::KEYFRAME_MIN_INTERVAL + Duration::from_millis(30));
        assert!(control().force_key, "o pedido guardado sai depois do intervalo");
        assert!(!control().force_key, "e só uma vez");
        end();
    }

    #[test]
    fn failed_reports_to_the_service_and_releases_the_pipeline() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let rt = rt();
        let (up, log) = up_log();
        begin(pipeline(), rt.handle().clone(), up).unwrap();
        failed("O sistema encerrou a captura de tela.");
        assert_eq!(log.lock().unwrap().last(), Some(&MediaUpdate::Failed("O sistema encerrou a captura de tela.".into())));
        assert!(active().is_none());
    }

    #[test]
    fn the_local_socket_requires_the_token_and_then_feeds_the_pipeline() {
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let rt = rt();
        rt.block_on(async {
            let media = pipeline();
            let (up, log) = up_log();
            begin(media.clone(), tokio::runtime::Handle::current(), up).unwrap();
            let (port, task) = serve("segredo-de-teste".into()).await.unwrap();

            // Token errado: a conexão é fechada sem aceitar nada.
            let mut bad = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            bad.write_all(&encode_frame(kind::HELLO, 0, 0, b"errado")).await.unwrap();
            bad.write_all(&encode_frame(kind::VIDEO, FLAG_KEY, 0, &annex_b(true))).await.unwrap();
            let mut sink = [0u8; 1];
            let closed = tokio::time::timeout(Duration::from_secs(2), bad.read(&mut sink)).await.expect("fechou a tempo");
            assert!(matches!(closed, Ok(0) | Err(_)));
            assert!(log.lock().unwrap().iter().all(|u| !matches!(u, MediaUpdate::Live { .. })), "nada passou sem o token");

            // Token certo: info + vídeo chegam, e o controle volta pelo mesmo soquete.
            let mut ok = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            ok.write_all(&encode_frame(kind::HELLO, 0, 0, b"segredo-de-teste")).await.unwrap();
            let mut size = Vec::new();
            size.extend_from_slice(&1920u32.to_le_bytes());
            size.extend_from_slice(&1080u32.to_le_bytes());
            ok.write_all(&encode_frame(kind::INFO, 0, 0, &size)).await.unwrap();
            ok.write_all(&encode_frame(kind::VIDEO, FLAG_KEY, 0, &annex_b(true))).await.unwrap();

            let mut reader = FrameReader::default();
            let mut buf = [0u8; 256];
            let control_frame = tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let n = ok.read(&mut buf).await.unwrap();
                    assert!(n > 0, "o soquete fechou");
                    reader.push(&buf[..n]);
                    if let Some(f) = reader.next_frame().unwrap() {
                        break f;
                    }
                }
            })
            .await
            .expect("o controle chegou");
            assert_eq!(control_frame.kind, kind::CONTROL);
            let c = unpack_control(i64::from_le_bytes(control_frame.payload.try_into().unwrap()));
            assert!(c.active);
            assert!(log.lock().unwrap().contains(&MediaUpdate::Live {
                encoder: encoder_name().into(),
                hardware: true,
                width: 1920,
                height: 1080
            }));
            task.abort();
            end();
        });
    }
}
