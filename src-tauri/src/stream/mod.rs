//! Transmissão de tela e som entre PCs (v0.4.0).
//!
//! Só pares já autorizados transmitem: a sinalização (oferta e resposta
//! WebRTC) passa pela mesma conexão em que o Nick#ID foi conferido em
//! `peers.rs` (quem é dono da sala) ou `friend.rs` (quem entrou na sala). Por
//! isso o sentido não importa: tanto o dono da sala quanto um amigo podem
//! transmitir.
//!
//! Fluxo:
//! 1. Quem transmite escolhe **o que** transmitir (uma janela ou a tela
//!    inteira) e **para quem** (um ou mais amigos conectados). A imagem é
//!    capturada e codificada uma vez (`media.rs`), e cada amigo recebe uma
//!    conexão WebRTC própria (`sender.rs`) com um `streamOffer`.
//! 2. No PC de cada amigo aparece **Jogar / Recusar**. Ao aceitar, o player
//!    (WebView2, que decodifica H.264 na GPU) responde com `streamAnswer`.
//! 3. As manetes de quem assiste voltam pelo canal "input" da conexão dele.
//! 4. Quem assiste pode sair (`streamLeave`) e voltar (`streamJoin`) enquanto
//!    a transmissão durar. Quem transmite encerra para todos com `streamStop`.

#[cfg(windows)]
mod aac_win;
pub mod audio_target;
#[cfg(windows)]
mod audio_win;
#[cfg(windows)]
mod capture_win;
pub mod congestion;
pub mod convert;
#[cfg(windows)]
mod encoder_win;
pub mod fmp4;
pub mod ingest;
pub mod mailbox;
pub mod media;
pub mod mse;
pub mod opus;
pub mod pacer;
pub mod sender;
pub mod touch;
#[cfg(windows)]
mod wgc_win;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;
use tokio::sync::mpsc::UnboundedSender;

use crate::auth::{Msg, PeerId};
use crate::controllers::{Hub, LinkKind};
use crate::rtc::NetConfig;
use crate::transport::Frame;
pub use media::CaptureSource;
use media::{MediaPipeline, MediaUpdate, SendParams};
use sender::{InputRouter, ViewerConn, ViewerEvent};
use touch::{TouchCmd, TouchRouter};

/// (v0.5.5) Este aparelho transmite a própria tela (Android e iOS). Nos testes também, para
/// exercitar a fonte `Device` sem um celular.
pub const CAN_SEND_DEVICE: bool = cfg!(any(target_os = "android", target_os = "ios", test));

/// (v0.5.5) Quem recebe os toques que o mouse de um PC faz na tela deste celular (veja `touch.rs`).
pub type TouchSink = Arc<dyn Fn(&[TouchCmd]) + Send + Sync>;

/// (v0.5.5) Qualidade da transmissão escolhida pelo dono do celular: automática (pela rota de
/// cada amigo, como sempre foi), ou forçada para rede local (alta) ou Internet (baixa).
#[derive(Debug, Clone, Copy, Default, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RouteProfile {
    #[default]
    Auto,
    Lan,
    Internet,
}

/// (v0.5.5) Sem notícias de um dedo por este tempo, ele é solto (um "up" perdido no canal sem
/// retransmissão não pode deixar o toque preso na tela do celular).
pub const TOUCH_IDLE_RELEASE: Duration = Duration::from_millis(1500);

/// Maior SDP aceito vindo do outro PC.
pub const MAX_SDP: usize = 64 * 1024;
/// Limite de amigos assistindo ao mesmo tempo (o upload cresce com cada um).
pub const MAX_VIEWERS: usize = 8;
/// (v0.5.3) Faixa aceita para o limite de taxa pedido por quem assiste (perfil do Remote Play).
pub const MIN_VIEWER_BITRATE: u32 = 1_000_000;
pub const MAX_VIEWER_BITRATE: u32 = 50_000_000;
/// (v0.5.3) Intervalo mínimo entre duas mudanças de limite do mesmo amigo (o celular reenvia o
/// pedido de tempos em tempos, então um pedido descartado aqui chega de novo logo depois).
pub const VIEWER_BITRATE_INTERVAL: Duration = Duration::from_millis(500);

/// (v0.5.3) Taxa de vídeo efetiva: a da rota (`base`) ou o menor limite pedido por quem assiste.
/// O codificador é um só para todos, então o pedido mais baixo vale para todos. Nunca sobe acima
/// da taxa da rota (quem assiste não consegue aumentar a taxa, só baixar).
pub fn effective_bitrate(base: u32, caps: impl IntoIterator<Item = u32>) -> u32 {
    caps.into_iter()
        .map(|c| c.clamp(MIN_VIEWER_BITRATE, MAX_VIEWER_BITRATE))
        .fold(base, u32::min)
}

#[cfg(windows)]
pub(crate) fn com_init() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    // Se a thread já tiver COM em outro modo, segue com ele.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// Uma janela que pode ser transmitida.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    /// Nome do executável, por exemplo `RetroArch.exe`.
    pub process: String,
    pub width: u32,
    pub height: u32,
    /// Janela minimizada: não manda imagem até ser restaurada.
    pub minimized: bool,
    /// (v0.6.0) Processo dono da janela (para capturar só o som dele). Não vai para a interface.
    #[serde(skip)]
    pub pid: u32,
}

/// O que dá para escolher em "Transmitir".
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceList {
    /// O Windows permite capturar uma janela só (Windows 10 1903 ou mais novo).
    pub can_capture_windows: bool,
    pub windows: Vec<WindowInfo>,
}

#[cfg(windows)]
fn list_sources() -> SourceList {
    let can = wgc_win::supported();
    SourceList { can_capture_windows: can, windows: if can { wgc_win::list_windows() } else { Vec::new() } }
}

#[cfg(not(windows))]
fn list_sources() -> SourceList {
    SourceList { can_capture_windows: false, windows: Vec::new() }
}

/// (v0.6.0) Resolve a escolha de som em um plano para a thread do áudio: o processo da janela,
/// o processo mais alto de um app aberto, ou a lista de exclusão.
fn audio_plan(source: CaptureSource, choice: Option<audio_target::AudioChoice>) -> Result<audio_target::AudioPlan, String> {
    use audio_target::{AudioChoice, AudioPlan};
    if source == CaptureSource::Device {
        // O celular captura o próprio som no código nativo (Android: excludeUid).
        return Ok(AudioPlan::None);
    }
    let window = matches!(source, CaptureSource::Window { .. });
    let choice = choice.unwrap_or_else(|| AudioChoice::default_for(window)).validated(window)?;
    match choice {
        AudioChoice::System => Ok(AudioPlan::System),
        AudioChoice::Exclude { apps } => Ok(AudioPlan::Exclude { apps }),
        #[cfg(windows)]
        AudioChoice::Window => {
            let CaptureSource::Window { id } = source else { unreachable!("conferido em validated") };
            let w = wgc_win::find_window(id).ok_or("A janela escolhida não está mais aberta. Atualize a lista.")?;
            let pid = audio_target::root_of(&audio_win::processes(), w.pid);
            let name = if w.process.is_empty() { w.title.clone() } else { w.process.clone() };
            Ok(AudioPlan::Include { pid, name })
        }
        #[cfg(windows)]
        AudioChoice::App { exe } => {
            let pid = audio_target::find_app(&audio_win::processes(), &exe).ok_or_else(|| format!("O app {exe} não está aberto."))?;
            Ok(AudioPlan::Include { pid, name: exe })
        }
        #[cfg(not(windows))]
        AudioChoice::Window | AudioChoice::App { .. } => Err("O som de um app só pode ser escolhido no Windows.".into()),
    }
}

/// Nome mostrado para a fonte; também confere que a janela ainda existe.
fn source_label(source: CaptureSource) -> Result<String, String> {
    match source {
        CaptureSource::Monitor => Ok("Tela inteira".into()),
        // (v0.5.5) Só o celular captura a própria tela (o Windows usa Monitor ou Window).
        CaptureSource::Device if CAN_SEND_DEVICE => Ok("Tela do celular".into()),
        CaptureSource::Device => Err("Só um celular transmite a tela dele.".into()),
        #[cfg(windows)]
        CaptureSource::Window { id } => wgc_win::find_window(id)
            .map(|w| w.title)
            .ok_or_else(|| "A janela escolhida não está mais aberta. Atualize a lista.".to_string()),
        #[cfg(not(windows))]
        CaptureSource::Window { .. } => Err("A captura de janela só funciona no Windows.".into()),
    }
}

/// Papel deste PC na sala em que o par está.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// Este PC é o dono da sala; o par entrou com convite.
    Host,
    /// Este PC entrou na sala do par.
    Guest,
}

struct Link {
    peer: PeerId,
    route: LinkKind,
    role: Role,
    tx: UnboundedSender<Frame>,
    /// Slot que o par já ocupa neste PC (amigo conectado à sala).
    hub_conn: Option<u64>,
    /// (v0.6.0) O par é uma TV (página `/tv`, aprovada pelo dono deste PC). Uma TV só assiste:
    /// não transmite, não manda manete nem mouse.
    tv: Option<TvLink>,
}

/// (v0.6.0) Como a TV recebe a transmissão.
#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TvRoute {
    /// WebRTC (H.264 + Opus), como os amigos: o menor atraso.
    Webrtc,
    /// fMP4 pelo WebSocket da página (`mse.rs`): para navegadores sem WebRTC.
    Mse,
}

#[derive(Clone)]
pub struct TvLink {
    pub out: mse::TvOut,
    pub route: TvRoute,
}

/// (v0.6.0) Conexão de quem assiste: WebRTC (amigos e TVs novas) ou MSE (TVs antigas).
#[derive(Clone)]
enum Conn {
    Rtc(Arc<ViewerConn>),
    Mse(Arc<mse::MseViewer>),
}

impl Conn {
    async fn stop(&self) {
        match self {
            Conn::Rtc(c) => c.stop().await,
            Conn::Mse(m) => m.stop(),
        }
    }

    fn rtc(&self) -> Option<&Arc<ViewerConn>> {
        match self {
            Conn::Rtc(c) => Some(c),
            Conn::Mse(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SendPhase {
    /// Abrindo a captura e o codificador.
    Preparing,
    Live,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ViewerPhase {
    /// Oferta enviada; esperando o amigo clicar em "Assistir".
    Invited,
    Connecting,
    Watching,
    /// Saiu, recusou ou a conexão caiu. Pode voltar enquanto a transmissão durar.
    Left,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ViewerView {
    pub link_id: u64,
    pub peer: String,
    pub route: LinkKind,
    pub phase: ViewerPhase,
    pub note: Option<String>,
    /// (v0.5.3) Limite de taxa pedido por este amigo (perfil do Remote Play), em bit/s.
    pub max_bitrate: Option<u32>,
    /// (v0.5.4) Limite automático pela perda que a rede deste amigo relata, em bit/s.
    pub auto_bitrate: Option<u32>,
    /// (v0.5.4) Largura máxima de imagem pedida por este amigo (tela do celular), em pixels.
    pub max_width: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingView {
    pub sid: u32,
    /// "Tela inteira" ou o título da janela.
    pub source: String,
    pub phase: SendPhase,
    pub encoder: Option<String>,
    pub hardware: Option<bool>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub warning: Option<String>,
    /// Taxa de vídeo atual, em bit/s (cada amigo recebe essa taxa).
    pub bitrate: u32,
    pub viewers: Vec<ViewerView>,
    /// (v0.5.5) A fonte é a tela deste celular.
    pub device: bool,
    /// (v0.5.5) O mouse de quem assiste pode tocar a tela (só com `device`).
    pub touch_control: bool,
    /// (v0.5.5) Qualidade: automática, rede local ou Internet.
    pub profile: RouteProfile,
    /// (v0.6.0) De onde vem o som ("Só o som de Jogo.exe", "Som do PC sem Discord.exe").
    pub audio: String,
    /// (v0.6.0) Estado atual do som (app excluído encontrado, sem som e por quê).
    pub audio_note: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WatchPhase {
    /// O par quer transmitir; esperando "Assistir" ou "Recusar".
    Offered,
    Watching,
    /// Você saiu ou recusou; a transmissão continua e dá para voltar.
    Left,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IncomingView {
    pub link_id: u64,
    pub sid: u32,
    pub peer: String,
    pub route: LinkKind,
    pub phase: WatchPhase,
    /// A oferta é a resposta a "Voltar à transmissão": o player abre sozinho.
    pub rejoin: bool,
    /// Muda a cada oferta nova (o player precisa de uma conexão nova).
    pub offer: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    pub id: u64,
    pub peer: String,
    pub fingerprint: String,
    pub route: LinkKind,
    pub role: Role,
    /// (v0.6.0) É uma TV, e por qual rota ela recebe (`None` = amigo).
    pub tv: Option<TvRoute>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StreamSnapshot {
    /// Este PC consegue transmitir (captura e codificação só existem no Windows).
    pub can_send: bool,
    pub links: Vec<LinkView>,
    pub outgoing: Option<OutgoingView>,
    pub incoming: Option<IncomingView>,
    /// Última mensagem para o usuário (fim da transmissão, erro).
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IceServerView {
    pub urls: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// O que o player precisa para responder à oferta.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ViewerOffer {
    pub sid: u32,
    pub sdp: String,
    pub peer: String,
    pub route: LinkKind,
    pub ice_servers: Vec<IceServerView>,
}

struct Viewer {
    phase: ViewerPhase,
    conn: Option<Conn>,
    /// Muda a cada conexão nova; eventos de conexões antigas são ignorados.
    gen: u64,
    note: Option<String>,
    /// (v0.5.3) Limite de taxa pedido por este amigo e quando ele mudou pela última vez.
    cap: Option<u32>,
    cap_at: Option<Instant>,
    /// (v0.5.4) Limite automático pela perda relatada pelo receptor (RTCP).
    auto_cap: Option<u32>,
    /// (v0.5.4) Largura máxima pedida por este amigo e quando mudou pela última vez.
    max_width: Option<u32>,
    width_at: Option<Instant>,
}

impl Viewer {
    fn invited(gen: u64) -> Self {
        Self {
            phase: ViewerPhase::Invited,
            conn: None,
            gen,
            note: None,
            cap: None,
            cap_at: None,
            auto_cap: None,
            max_width: None,
            width_at: None,
        }
    }

    fn active(&self) -> bool {
        self.phase != ViewerPhase::Left
    }
}

struct Broadcast {
    sid: u32,
    source: String,
    media: Arc<MediaPipeline>,
    /// (v0.5.3) Taxa da rota (LAN ou Internet), antes dos limites pedidos por quem assiste.
    base_bitrate: u32,
    viewers: BTreeMap<u64, Viewer>,
    phase: SendPhase,
    encoder: Option<(String, bool, u32, u32)>,
    warning: Option<String>,
    next_gen: u64,
    /// (v0.4.3) Chaves públicas de amigos que estavam assistindo quando a conexão deles com
    /// este PC caiu. Quando o mesmo amigo volta a se conectar, recebe a oferta de novo sozinho,
    /// sem ninguém precisar parar e transmitir outra vez.
    away: BTreeSet<String>,
    /// (v0.5.5) A fonte é a tela deste celular (`CaptureSource::Device`): só nela o mouse de
    /// quem assiste pode tocar a tela.
    device: bool,
    /// (v0.5.5) Qualidade escolhida pelo dono (automática, rede local ou Internet).
    profile: RouteProfile,
    /// (v0.6.0) De onde vem o som e o estado atual dele.
    audio: String,
    audio_note: Option<String>,
}

impl Broadcast {
    /// (v0.5.5) Taxa de vídeo de partida conforme o perfil: o da rota dos amigos (`Auto`, como
    /// sempre foi) ou o valor fixo da rede local / da Internet.
    fn profile_base(&self) -> u32 {
        match self.profile {
            RouteProfile::Auto => self.base_bitrate,
            RouteProfile::Lan => SendParams::for_route(LinkKind::Lan).video_bitrate,
            RouteProfile::Internet => SendParams::for_route(LinkKind::Internet).video_bitrate,
        }
    }

    /// (v0.5.3) Reaplica a taxa de vídeo depois de mudar a rota ou o limite de alguém.
    ///
    /// (v0.5.4) Também os limites automáticos (perda na rede de cada amigo) e a largura máxima.
    fn apply_bitrate(&self) {
        let active = || self.viewers.values().filter(|v| v.active());
        let caps = active().flat_map(|v| [v.cap, v.auto_cap]).flatten();
        let bps = effective_bitrate(self.profile_base(), caps);
        if self.media.video_bitrate() != bps {
            self.media.set_video_bitrate(bps);
        }
        // Sem pedidos, `u32::MAX` volta para a largura da rota (`set_max_width` limita).
        self.media.set_max_width(active().filter_map(|v| v.max_width).fold(u32::MAX, u32::min));
    }
}

struct Incoming {
    link_id: u64,
    sid: u32,
    sdp: Option<String>,
    phase: WatchPhase,
    rejoin_pending: bool,
    rejoin: bool,
    offer: u32,
}

#[derive(Default)]
struct SState {
    links: BTreeMap<u64, Link>,
    next_link: u64,
    next_sid: u32,
    broadcast: Option<Broadcast>,
    incoming: Option<Incoming>,
    notice: Option<String>,
    /// (v0.4.3) Quem assistia (chave pública do amigo, sid) quando a conexão caiu. Se a mesma
    /// transmissão chegar de novo pelo mesmo amigo, o player abre sozinho (como em "Voltar").
    resume_hint: Option<(String, u32)>,
    /// (v0.5.5) O dono deste celular permitiu que o mouse de quem assiste toque a tela dele.
    /// Começa desligado em toda transmissão.
    touch_control: bool,
}

type Listener = Box<dyn Fn(StreamSnapshot) + Send + Sync>;

pub struct StreamService {
    hub: Arc<Hub>,
    net_path: Option<PathBuf>,
    state: Mutex<SState>,
    listener: Mutex<Option<Listener>>,
    /// Só nos testes: sem STUN.
    net_override: Mutex<Option<NetConfig>>,
    /// (v0.5.5) Dedos que o mouse de quem assiste põe na tela deste celular.
    touch: Mutex<TouchRouter>,
    touch_sink: Mutex<Option<TouchSink>>,
    /// Toques validados entregues ao executor (para o diagnóstico `touch_diag`).
    touch_received: std::sync::atomic::AtomicU64,
    me: Weak<StreamService>,
}

fn send(tx: &UnboundedSender<Frame>, m: &Msg) {
    let _ = tx.send(Frame::Text(serde_json::to_string(m).unwrap_or_default()));
}

fn valid_sdp(sdp: &str) -> bool {
    !sdp.is_empty() && sdp.len() <= MAX_SDP && sdp.starts_with("v=0")
}

fn short(reason: &str) -> String {
    reason.chars().take(200).collect()
}

fn stop_later(conns: Vec<Conn>) {
    if conns.is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        for c in conns {
            c.stop().await;
        }
    });
}

/// Remove o par ao ser descartado: chamado quando a sessão dele termina.
pub struct LinkGuard {
    svc: Arc<StreamService>,
    pub id: u64,
}

impl Drop for LinkGuard {
    fn drop(&mut self) {
        self.svc.unregister(self.id);
    }
}

impl StreamService {
    pub fn new(hub: Arc<Hub>, net_path: Option<PathBuf>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            hub,
            net_path,
            state: Mutex::new(SState { next_sid: 1, next_link: 1, ..Default::default() }),
            listener: Mutex::new(None),
            net_override: Mutex::new(None),
            touch: Mutex::new(TouchRouter::default()),
            touch_sink: Mutex::new(None),
            touch_received: std::sync::atomic::AtomicU64::new(0),
            me: me.clone(),
        })
    }

    #[cfg(test)]
    pub fn offline_mode(&self) {
        *self.net_override.lock().unwrap() = Some(NetConfig { stun_servers: vec![], turn_servers: vec![] });
    }

    pub fn set_listener(&self, f: impl Fn(StreamSnapshot) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
    }

    // -----------------------------------------------------------------------
    // (v0.5.5) Mouse do PC tocando a tela deste celular (veja `touch.rs`)
    // -----------------------------------------------------------------------

    /// Define quem executa os toques (no Android, o `TouchInjectorService`). Sem executor, o
    /// controle pelo mouse fica indisponível mesmo com a permissão ligada.
    pub fn set_touch_sink(&self, sink: TouchSink) {
        *self.touch_sink.lock().unwrap_or_else(|p| p.into_inner()) = Some(sink);
    }

    fn touch_sink(&self) -> Option<TouchSink> {
        self.touch_sink.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn run_touch(&self, cmds: Vec<TouchCmd>) {
        if cmds.is_empty() {
            return;
        }
        self.touch_received.fetch_add(cmds.len() as u64, std::sync::atomic::Ordering::Relaxed);
        if let Some(sink) = self.touch_sink() {
            sink(&cmds);
        }
    }

    /// Solta os dedos de um amigo (`Some`) ou de todos (`None`): saiu, caiu, perdeu a permissão
    /// ou a transmissão acabou. Nenhum toque pode ficar preso na tela do celular.
    fn release_touch(&self, link: Option<u64>) {
        let cmds = {
            let mut r = self.touch.lock().unwrap_or_else(|p| p.into_inner());
            match link {
                Some(id) => r.release(id),
                None => r.release_all(),
            }
        };
        self.run_touch(cmds);
    }

    /// Liga ou desliga a permissão de o mouse de quem assiste tocar a tela. Desligar solta tudo
    /// na hora. Só vale numa transmissão da tela do celular.
    pub fn set_touch_control(&self, on: bool) -> Result<(), String> {
        let conns = {
            let mut st = self.lock();
            let b = st.broadcast.as_ref().filter(|b| b.device).ok_or("Só dá para liberar o mouse transmitindo a tela do celular.")?;
            let conns: Vec<Arc<ViewerConn>> = b.viewers.values().filter_map(|v| v.conn.as_ref().and_then(Conn::rtc).cloned()).collect();
            st.touch_control = on;
            conns
        };
        if !on {
            self.release_touch(None);
        }
        // Quem assiste fica sabendo na hora (o player mostra ou esconde o botão do mouse).
        tauri::async_runtime::spawn(async move {
            for c in conns {
                c.set_touch(on).await;
            }
        });
        self.publish();
        Ok(())
    }

    /// Um evento de ponteiro de quem assiste (`link_id`, conexão `gen`). Só é executado se: a
    /// transmissão é a tela deste celular, o dono permitiu, o amigo ainda está na transmissão
    /// e há um executor.
    fn on_pointer(&self, sid: u32, link_id: u64, gen: u64, ev: touch::PointerEvent) {
        let allowed = {
            let st = self.lock();
            // (v0.6.0) Uma TV nunca toca a tela.
            st.touch_control
                && !st.links.get(&link_id).is_some_and(|l| l.tv.is_some())
                && st
                    .broadcast
                    .as_ref()
                    .filter(|b| b.sid == sid && b.device)
                    .and_then(|b| b.viewers.get(&link_id))
                    .is_some_and(|v| v.gen == gen && v.phase == ViewerPhase::Watching)
        };
        if !allowed {
            return;
        }
        let cmds = self.touch.lock().unwrap_or_else(|p| p.into_inner()).apply(link_id, ev, Instant::now());
        self.run_touch(cmds);
    }

    /// Chamado de tempos em tempos: solta dedos sem notícia (um "up" perdido).
    pub fn touch_tick(&self) {
        let cmds = self.touch.lock().unwrap_or_else(|p| p.into_inner()).expire(Instant::now(), TOUCH_IDLE_RELEASE);
        self.run_touch(cmds);
    }

    /// Escolhe a qualidade da transmissão: automática, rede local ou Internet.
    pub fn set_profile(&self, profile: RouteProfile) -> Result<(), String> {
        {
            let mut st = self.lock();
            let b = st.broadcast.as_mut().ok_or("Nenhuma transmissão em andamento.")?;
            b.profile = profile;
            b.apply_bitrate();
        }
        self.publish();
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, SState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn net_config(&self) -> NetConfig {
        if let Some(c) = self.net_override.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            return c;
        }
        self.net_path.as_deref().map(NetConfig::load).unwrap_or_default()
    }

    fn snapshot_locked(st: &SState) -> StreamSnapshot {
        let peer_of = |id: &u64| st.links.get(id).map(|l| (l.peer.display(), l.route));
        StreamSnapshot {
            can_send: cfg!(windows) || CAN_SEND_DEVICE,
            links: st
                .links
                .iter()
                .map(|(&id, l)| LinkView {
                    id,
                    peer: l.peer.display(),
                    fingerprint: l.peer.fingerprint(),
                    route: l.route,
                    role: l.role,
                    tv: l.tv.as_ref().map(|t| t.route),
                })
                .collect(),
            outgoing: st.broadcast.as_ref().map(|b| OutgoingView {
                sid: b.sid,
                source: b.source.clone(),
                phase: b.phase,
                encoder: b.encoder.as_ref().map(|e| e.0.clone()),
                hardware: b.encoder.as_ref().map(|e| e.1),
                width: b.encoder.as_ref().map(|e| e.2),
                height: b.encoder.as_ref().map(|e| e.3),
                warning: b.warning.clone(),
                bitrate: b.media.video_bitrate(),
                viewers: b
                    .viewers
                    .iter()
                    .filter_map(|(id, v)| {
                        let (peer, route) = peer_of(id)?;
                        Some(ViewerView {
                            link_id: *id,
                            peer,
                            route,
                            phase: v.phase,
                            note: v.note.clone(),
                            max_bitrate: v.cap,
                            auto_bitrate: v.auto_cap,
                            max_width: v.max_width,
                        })
                    })
                    .collect(),
                device: b.device,
                touch_control: b.device && st.touch_control,
                profile: b.profile,
                audio: b.audio.clone(),
                audio_note: b.audio_note.clone(),
            }),
            incoming: st.incoming.as_ref().and_then(|i| {
                let (peer, route) = peer_of(&i.link_id)?;
                Some(IncomingView { link_id: i.link_id, sid: i.sid, peer, route, phase: i.phase, rejoin: i.rejoin, offer: i.offer })
            }),
            notice: st.notice.clone(),
        }
    }

    pub fn snapshot(&self) -> StreamSnapshot {
        Self::snapshot_locked(&self.lock())
    }

    fn publish(&self) {
        let snap = self.snapshot();
        if let Some(l) = self.listener.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            l(snap);
        }
    }

    fn mutate<R>(&self, f: impl FnOnce(&mut SState) -> R) -> R {
        let r = f(&mut self.lock());
        self.publish();
        r
    }

    // -----------------------------------------------------------------------
    // Sessões autorizadas
    // -----------------------------------------------------------------------

    /// Registra uma sessão autenticada. A transmissão só é possível enquanto o guard existir.
    pub fn register(self: &Arc<Self>, peer: PeerId, route: LinkKind, role: Role, tx: UnboundedSender<Frame>, hub_conn: Option<u64>) -> LinkGuard {
        self.register_link(peer, route, role, tx, hub_conn, None)
    }

    /// (v0.6.0) Registra uma TV já aprovada pelo dono deste PC (`tv.rs`). Ela aparece na lista
    /// "Para quem" da transmissão. Se houver uma transmissão em andamento, a TV já é convidada
    /// (aprovar a TV é a decisão de deixá-la assistir).
    pub fn register_tv(self: &Arc<Self>, peer: PeerId, tv: TvLink) -> LinkGuard {
        let tx = tv.out.tx.clone();
        let guard = self.register_link(peer, LinkKind::Lan, Role::Host, tx, None, Some(tv));
        let sid = self.lock().broadcast.as_ref().map(|b| b.sid);
        if let Some(sid) = sid {
            let (me, id) = (self.clone(), guard.id);
            tauri::async_runtime::spawn(async move {
                let _ = me.invite_inner(sid, id).await;
            });
        }
        guard
    }

    /// (v0.6.0) A TV trocou de rota (o WebRTC não mostrou imagem): se ela está na transmissão,
    /// recebe uma conexão nova pela rota nova.
    pub fn set_tv_route(self: &Arc<Self>, link_id: u64, route: TvRoute) {
        let sid = self.mutate(|st| {
            let tv = st.links.get_mut(&link_id)?.tv.as_mut()?;
            if tv.route == route {
                return None;
            }
            tv.route = route;
            st.broadcast.as_ref().filter(|b| b.viewers.get(&link_id).is_some_and(|v| v.active())).map(|b| b.sid)
        });
        if let Some(sid) = sid {
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                let _ = me.invite_inner(sid, link_id).await;
            });
        }
    }

    fn register_link(
        self: &Arc<Self>,
        peer: PeerId,
        route: LinkKind,
        role: Role,
        tx: UnboundedSender<Frame>,
        hub_conn: Option<u64>,
        tv: Option<TvLink>,
    ) -> LinkGuard {
        let key = peer.public_key.clone();
        let (id, rejoin_sid) = self.mutate(|st| {
            let id = st.next_link;
            st.next_link += 1;
            st.links.insert(id, Link { peer, route, role, tx, hub_conn, tv });
            // (v0.4.3) Amigo que assistia e perdeu a conexão: volta a ser convidado sozinho.
            let rejoin = st.broadcast.as_mut().and_then(|b| b.away.remove(&key).then_some(b.sid));
            (id, rejoin)
        });
        if let Some(sid) = rejoin_sid {
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                let _ = me.invite_inner(sid, id).await;
            });
        }
        LinkGuard { svc: self.clone(), id }
    }

    fn unregister(&self, id: u64) {
        self.release_touch(Some(id));
        let stale = self.mutate(|st| {
            let link = st.links.remove(&id)?;
            if let Some(inc) = take_if(&mut st.incoming, |i| i.link_id == id) {
                if inc.phase == WatchPhase::Left {
                    st.notice = Some(format!("A conexão com {} terminou; a transmissão foi fechada.", link.peer.display()));
                } else {
                    // (v0.4.3) Quem assistia não perde a transmissão: se o amigo ainda estiver
                    // transmitindo quando a conexão voltar, o player reabre sozinho.
                    st.resume_hint = Some((link.peer.public_key.clone(), inc.sid));
                    st.notice = Some(format!(
                        "A conexão com {} caiu. Se ele ainda estiver transmitindo, a imagem volta sozinha quando a conexão voltar.",
                        link.peer.display()
                    ));
                }
            }
            // A transmissão continua para os outros amigos. Quem estava assistindo fica
            // marcado para ser convidado de novo quando reconectar ("away").
            //
            // (v0.5.8) Se o amigo já voltou por outra sessão antes de esta terminar (reconexão
            // rápida: a sessão nova entra e só depois a antiga cai), o `register` da nova não
            // achou ninguém em "away" e ele ficaria sem convite. Nesse caso o convite vai já
            // para a sessão nova.
            let key = link.peer.public_key.clone();
            let newer = st.links.iter().find(|(_, l)| l.peer.public_key == key).map(|(&lid, _)| lid);
            let mut reinvite = None;
            let viewer = st.broadcast.as_mut().and_then(|b| {
                let v = b.viewers.remove(&id)?;
                if v.phase != ViewerPhase::Left {
                    match newer {
                        Some(lid) if !b.viewers.contains_key(&lid) => reinvite = Some((b.sid, lid)),
                        Some(_) => {}
                        None => {
                            b.away.insert(key.clone());
                        }
                    }
                }
                // (v0.5.3) O limite de taxa dele deixa de valer.
                b.apply_bitrate();
                Some(v)
            });
            Some((viewer.and_then(|v| v.conn), reinvite))
        });
        let Some((stale, reinvite)) = stale else { return };
        stop_later(stale.into_iter().collect());
        if let (Some((sid, lid)), Some(me)) = (reinvite, self.me.upgrade()) {
            tauri::async_runtime::spawn(async move {
                let _ = me.invite_inner(sid, lid).await;
            });
        }
    }

    /// Texto recebido do par na sessão. Devolve `true` se era uma mensagem de transmissão.
    pub fn on_text(&self, link_id: u64, text: &str) -> bool {
        if text.len() > MAX_SDP + 1024 {
            return false;
        }
        match serde_json::from_str::<Msg>(text) {
            Ok(m) => self.on_message(link_id, m),
            Err(_) => false,
        }
    }

    pub fn on_message(&self, link_id: u64, m: Msg) -> bool {
        // (v0.6.0) Uma TV só responde a ofertas, sai e volta: nunca transmite para este aparelho
        // nem encerra a transmissão dele.
        let is_tv = self.lock().links.get(&link_id).is_some_and(|l| l.tv.is_some());
        if is_tv && matches!(m, Msg::StreamOffer { .. } | Msg::StreamStop { .. }) {
            return true;
        }
        match m {
            Msg::StreamOffer { sid, sdp } => self.on_offer(link_id, sid, sdp),
            Msg::StreamAnswer { sid, sdp } => self.on_answer(link_id, sid, sdp),
            Msg::StreamStop { sid, reason } => self.on_stop(link_id, sid, short(&reason)),
            Msg::StreamLeave { sid, reason } => self.on_leave(link_id, sid, short(&reason)),
            Msg::StreamJoin { sid } => self.on_join(link_id, sid),
            _ => return false,
        }
        true
    }

    // -----------------------------------------------------------------------
    // Lado de quem transmite
    // -----------------------------------------------------------------------

    /// Janelas que dá para transmitir.
    pub fn sources(&self) -> SourceList {
        list_sources()
    }

    /// Começa a transmitir `source` para os amigos `link_ids`, com o som padrão da fonte (só o da
    /// janela, ou o do PC inteiro na tela inteira).
    pub async fn start(&self, source: CaptureSource, link_ids: Vec<u64>) -> Result<(), String> {
        self.start_with_audio(source, link_ids, None).await
    }

    /// (v0.6.0) Igual a `start`, escolhendo de onde vem o som (`audio_target.rs`).
    pub async fn start_with_audio(&self, source: CaptureSource, link_ids: Vec<u64>, audio: Option<audio_target::AudioChoice>) -> Result<(), String> {
        if !(cfg!(windows) || CAN_SEND_DEVICE) {
            return Err("A transmissão de tela só funciona no Windows e no celular.".into());
        }
        let mut ids = link_ids;
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err("Escolha pelo menos um amigo para assistir.".into());
        }
        if ids.len() > MAX_VIEWERS {
            return Err(format!("Dá para transmitir para no máximo {MAX_VIEWERS} amigos ao mesmo tempo."));
        }
        let label = source_label(source)?;
        // (v0.6.0) O som é resolvido antes: um app que não está aberto recusa a transmissão na
        // hora, em vez de começar mudo.
        let plan = audio_plan(source, audio)?;
        let audio_label = audio_target::plan_label(&plan);
        let (sid, media) = {
            let mut st = self.lock();
            if st.broadcast.is_some() {
                return Err("Você já está transmitindo. Pare a transmissão atual primeiro.".into());
            }
            let routes: Vec<LinkKind> =
                ids.iter().map(|id| st.links.get(id).map(|l| l.route)).collect::<Option<_>>().ok_or("Um dos amigos não está mais conectado.")?;
            let media = MediaPipeline::new(SendParams::for_routes(routes));
            media.set_audio_plan(plan);
            let sid = st.next_sid;
            st.next_sid = st.next_sid.wrapping_add(1).max(1);
            st.broadcast = Some(Broadcast {
                sid,
                source: label,
                base_bitrate: media.video_bitrate(),
                media: media.clone(),
                viewers: BTreeMap::new(),
                phase: SendPhase::Preparing,
                encoder: None,
                warning: None,
                next_gen: 1,
                away: BTreeSet::new(),
                device: source == CaptureSource::Device,
                profile: RouteProfile::Auto,
                audio: audio_label,
                audio_note: None,
            });
            // (v0.5.5) Controle pelo mouse: sempre desligado numa transmissão nova.
            st.touch_control = false;
            st.notice = None;
            (sid, media)
        };
        self.publish();

        // A fonte abre antes de convidar: se a janela não puder ser capturada, ninguém recebe convite.
        let rt = tokio::runtime::Handle::current();
        let me = self.me.clone();
        let up = Arc::new(move |u: MediaUpdate| {
            if let Some(me) = me.upgrade() {
                me.on_media_update(sid, u);
            }
        });
        let m = media.clone();
        let opened = tokio::task::spawn_blocking(move || m.start(source, rt, up)).await.map_err(|e| e.to_string()).and_then(|r| r);
        if let Err(e) = opened {
            self.end_broadcast(sid, Some(e.clone()));
            return Err(e);
        }
        for id in ids {
            // Um amigo que falhar não impede os outros.
            let _ = self.invite_inner(sid, id).await;
        }
        Ok(())
    }

    /// Convida mais um amigo para a transmissão em andamento.
    pub async fn invite(&self, link_id: u64) -> Result<(), String> {
        let sid = {
            let st = self.lock();
            let b = st.broadcast.as_ref().ok_or("Nenhuma transmissão em andamento.")?;
            let active = b.viewers.values().filter(|v| v.phase != ViewerPhase::Left).count();
            if !b.viewers.contains_key(&link_id) && active >= MAX_VIEWERS {
                return Err(format!("Dá para transmitir para no máximo {MAX_VIEWERS} amigos ao mesmo tempo."));
            }
            b.sid
        };
        self.invite_inner(sid, link_id).await
    }

    /// Cria (ou recria) a conexão de um amigo e manda a oferta.
    async fn invite_inner(&self, sid: u32, link_id: u64) -> Result<(), String> {
        let (media, peer, route, hub_conn, gen, old, tv) = {
            let mut st = self.lock();
            let link = st.links.get(&link_id).ok_or("Este amigo não está mais conectado.")?;
            let (peer, route, hub_conn, tv) = (link.peer.clone(), link.route, link.hub_conn, link.tv.clone());
            let b = st.broadcast.as_mut().filter(|b| b.sid == sid).ok_or("A transmissão terminou.")?;
            let gen = b.next_gen;
            b.next_gen += 1;
            let old = b.viewers.insert(link_id, Viewer::invited(gen)).and_then(|v| v.conn);
            // Com alguém pela Internet, a taxa cai para a da Internet (vale para todos).
            let internet = SendParams::for_route(LinkKind::Internet).video_bitrate;
            if route == LinkKind::Internet && b.base_bitrate > internet {
                b.base_bitrate = internet;
            }
            // (v0.5.3) Conexão nova começa sem limite (o celular manda o dele de novo ao conectar).
            b.apply_bitrate();
            (b.media.clone(), peer, route, hub_conn, gen, old, tv)
        };
        stop_later(old.into_iter().collect());
        self.publish();

        let me = self.me.clone();
        let on_event = Arc::new(move |ev: ViewerEvent| {
            if let Some(me) = me.upgrade() {
                me.on_viewer_event(sid, link_id, gen, ev);
            }
        });
        // (v0.6.0) TV pela rota MSE: a mídia vai pelo WebSocket da página, sem oferta WebRTC.
        if let Some(TvLink { out, route: TvRoute::Mse }) = &tv {
            let viewer = mse::MseViewer::start(media, out.clone(), on_event);
            let kept = self.mutate(|st| {
                match st.broadcast.as_mut().filter(|b| b.sid == sid).and_then(|b| b.viewers.get_mut(&link_id)) {
                    Some(v) if v.gen == gen => {
                        v.conn = Some(Conn::Mse(viewer.clone()));
                        v.phase = ViewerPhase::Connecting;
                        true
                    }
                    _ => false,
                }
            });
            if !kept {
                viewer.stop();
                return Err("A transmissão foi cancelada.".into());
            }
            return Ok(());
        }
        // (v0.6.0) Uma TV não manda manete: o canal "input" dela não chega ao Hub.
        let inputs = if tv.is_some() {
            InputRouter::disabled(self.hub.clone())
        } else {
            InputRouter::new(self.hub.clone(), &peer.display(), &peer.public_key, route, hub_conn)
        };
        let conn = match ViewerConn::new(&self.net_config(), &media, inputs, on_event).await {
            Ok(c) => Arc::new(c),
            Err(e) => {
                self.set_viewer(sid, link_id, gen, ViewerPhase::Left, Some(e.clone()));
                return Err(e);
            }
        };
        // O amigo pode ter saído, ou a transmissão acabado, enquanto a conexão era preparada.
        let tx = {
            let mut guard = self.lock();
            let st = &mut *guard;
            let tx = st.links.get(&link_id).map(|l| l.tx.clone());
            match (st.broadcast.as_mut().filter(|b| b.sid == sid).and_then(|b| b.viewers.get_mut(&link_id)), tx) {
                (Some(v), Some(tx)) if v.gen == gen => {
                    v.conn = Some(Conn::Rtc(conn.clone()));
                    Some(tx)
                }
                _ => None,
            }
        };
        let Some(tx) = tx else {
            conn.stop().await;
            return Err("A transmissão foi cancelada.".into());
        };
        // (v0.5.5) O amigo já nasce sabendo se o mouse pode tocar a tela.
        let touch = {
            let st = self.lock();
            st.touch_control && st.broadcast.as_ref().is_some_and(|b| b.device)
        };
        conn.set_touch(touch).await;
        send(&tx, &Msg::StreamOffer { sid, sdp: conn.offer.clone() });
        self.publish();
        Ok(())
    }

    fn set_viewer(&self, sid: u32, link_id: u64, gen: u64, phase: ViewerPhase, note: Option<String>) -> Option<Conn> {
        self.mutate(|st| {
            let b = st.broadcast.as_mut().filter(|b| b.sid == sid)?;
            let v = b.viewers.get_mut(&link_id).filter(|v| v.gen == gen)?;
            v.phase = phase;
            v.note = note;
            let stale = if phase == ViewerPhase::Left {
                // (v0.5.3) Quem saiu não limita mais a taxa dos outros.
                // (v0.5.4) Nem a resolução, nem o limite automático da rede dele.
                v.cap = None;
                v.auto_cap = None;
                v.max_width = None;
                v.conn.take()
            } else {
                None
            };
            b.apply_bitrate();
            stale
        })
    }

    /// (v0.5.3) Quem assiste pediu um limite de taxa (perfil do Remote Play). Só vale para a
    /// conexão atual dele, dentro da faixa aceita e no máximo a cada `VIEWER_BITRATE_INTERVAL`.
    fn set_viewer_cap(&self, sid: u32, link_id: u64, gen: u64, cap: Option<u32>) {
        let cap = cap.map(|c| c.clamp(MIN_VIEWER_BITRATE, MAX_VIEWER_BITRATE));
        let changed = {
            let mut st = self.lock();
            let Some(b) = st.broadcast.as_mut().filter(|b| b.sid == sid) else { return };
            let Some(v) = b.viewers.get_mut(&link_id).filter(|v| v.gen == gen && v.phase != ViewerPhase::Left) else {
                return;
            };
            let now = Instant::now();
            if v.cap == cap || v.cap_at.is_some_and(|t| now.duration_since(t) < VIEWER_BITRATE_INTERVAL) {
                false
            } else {
                v.cap = cap;
                v.cap_at = Some(now);
                b.apply_bitrate();
                true
            }
        };
        if changed {
            self.publish();
        }
    }

    /// (v0.5.4) Largura máxima pedida por quem assiste. Mesmas regras do limite de taxa: só a
    /// conexão atual, no máximo uma mudança a cada `VIEWER_BITRATE_INTERVAL`, e nunca acima
    /// da largura da rota (quem assiste só consegue **baixar** a resolução).
    fn set_viewer_width(&self, sid: u32, link_id: u64, gen: u64, px: Option<u32>) {
        let px = px.map(|p| p.clamp(sender::MIN_VIEWER_WIDTH, sender::MAX_VIEWER_WIDTH));
        let changed = {
            let mut st = self.lock();
            let Some(b) = st.broadcast.as_mut().filter(|b| b.sid == sid) else { return };
            let Some(v) = b.viewers.get_mut(&link_id).filter(|v| v.gen == gen && v.active()) else { return };
            let now = Instant::now();
            if v.max_width == px || v.width_at.is_some_and(|t| now.duration_since(t) < VIEWER_BITRATE_INTERVAL) {
                false
            } else {
                v.max_width = px;
                v.width_at = Some(now);
                b.apply_bitrate();
                true
            }
        };
        if changed {
            self.publish();
        }
    }

    /// (v0.5.4) Limite automático calculado pela perda que o receptor relata (`LossController`).
    /// Não vem de texto enviado por quem assiste: só dos relatórios RTCP da conexão dele.
    fn set_viewer_auto_cap(&self, sid: u32, link_id: u64, gen: u64, cap: Option<u32>) {
        let cap = cap.map(|c| c.clamp(MIN_VIEWER_BITRATE, MAX_VIEWER_BITRATE));
        let changed = {
            let mut st = self.lock();
            let Some(b) = st.broadcast.as_mut().filter(|b| b.sid == sid) else { return };
            let Some(v) = b.viewers.get_mut(&link_id).filter(|v| v.gen == gen && v.active()) else { return };
            if v.auto_cap == cap {
                false
            } else {
                v.auto_cap = cap;
                b.apply_bitrate();
                true
            }
        };
        if changed {
            self.publish();
        }
    }

    fn on_viewer_event(&self, sid: u32, link_id: u64, gen: u64, ev: ViewerEvent) {
        let stale = match ev {
            ViewerEvent::Connected => self.set_viewer(sid, link_id, gen, ViewerPhase::Watching, None),
            ViewerEvent::Failed => self.set_viewer(sid, link_id, gen, ViewerPhase::Left, Some("A conexão caiu.".into())),
            ViewerEvent::Closed => {
                let watching = {
                    let st = self.lock();
                    st.broadcast
                        .as_ref()
                        .filter(|b| b.sid == sid)
                        .and_then(|b| b.viewers.get(&link_id))
                        .is_some_and(|v| v.gen == gen && v.phase != ViewerPhase::Left)
                };
                if watching {
                    self.set_viewer(sid, link_id, gen, ViewerPhase::Left, None)
                } else {
                    None
                }
            }
            ViewerEvent::MaxBitrate(cap) => {
                self.set_viewer_cap(sid, link_id, gen, cap);
                None
            }
            ViewerEvent::MaxWidth(px) => {
                self.set_viewer_width(sid, link_id, gen, px);
                None
            }
            ViewerEvent::Congestion(cap) => {
                self.set_viewer_auto_cap(sid, link_id, gen, cap);
                None
            }
            ViewerEvent::Pointer(p) => {
                self.on_pointer(sid, link_id, gen, p);
                None
            }
        };
        // (v0.5.5) Quem saiu ou caiu não deixa dedo preso na tela do celular.
        if matches!(ev, ViewerEvent::Failed | ViewerEvent::Closed) {
            self.release_touch(Some(link_id));
        }
        stop_later(stale.into_iter().collect());
    }

    fn on_answer(&self, link_id: u64, sid: u32, sdp: String) {
        let conn = self.mutate(|st| {
            let v = st.broadcast.as_mut().filter(|b| b.sid == sid)?.viewers.get_mut(&link_id)?;
            if !valid_sdp(&sdp) || v.phase != ViewerPhase::Invited {
                return None;
            }
            v.phase = ViewerPhase::Connecting;
            v.conn.as_ref().and_then(Conn::rtc).cloned().map(|c| (c, v.gen))
        });
        let Some((conn, gen)) = conn else { return };
        let me = self.me.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = conn.accept_answer(&sdp).await {
                if let Some(me) = me.upgrade() {
                    let stale = me.set_viewer(sid, link_id, gen, ViewerPhase::Left, Some(e));
                    stop_later(stale.into_iter().collect());
                }
            }
        });
    }

    /// O amigo saiu ou recusou. A transmissão continua para os outros.
    fn on_leave(&self, link_id: u64, sid: u32, reason: String) {
        self.release_touch(Some(link_id));
        let stale = self.mutate(|st| {
            let b = st.broadcast.as_mut().filter(|b| b.sid == sid)?;
            let v = b.viewers.get_mut(&link_id)?;
            v.phase = ViewerPhase::Left;
            v.note = (!reason.is_empty()).then_some(reason);
            v.cap = None;
            let conn = v.conn.take();
            b.apply_bitrate();
            conn
        });
        stop_later(stale.into_iter().collect());
    }

    /// O amigo quer voltar. Só quem foi convidado para esta transmissão pode.
    fn on_join(&self, link_id: u64, sid: u32) {
        let (invited, tx) = {
            let st = self.lock();
            let invited = st.broadcast.as_ref().is_some_and(|b| b.sid == sid && b.viewers.contains_key(&link_id));
            (invited, st.links.get(&link_id).map(|l| l.tx.clone()))
        };
        if !invited {
            // Transmissão antiga ou amigo não convidado: avisa para ele limpar a tela.
            if let Some(tx) = tx {
                send(&tx, &Msg::StreamStop { sid, reason: "Esta transmissão já terminou.".into() });
            }
            return;
        }
        let Some(me) = self.me.upgrade() else { return };
        tauri::async_runtime::spawn(async move {
            let _ = me.invite_inner(sid, link_id).await;
        });
    }

    fn on_media_update(&self, sid: u32, u: MediaUpdate) {
        if let MediaUpdate::Failed(e) = u {
            return self.end_broadcast(sid, Some(e));
        }
        self.mutate(|st| {
            let Some(b) = st.broadcast.as_mut().filter(|b| b.sid == sid) else { return };
            match u {
                MediaUpdate::Live { encoder, hardware, width, height } => {
                    b.phase = SendPhase::Live;
                    b.encoder = Some((encoder, hardware, width, height));
                }
                // Texto vazio = o problema passou (por exemplo, a captura da tela voltou).
                MediaUpdate::Warning(w) => b.warning = (!w.is_empty()).then_some(w),
                MediaUpdate::Audio(a) => b.audio_note = (!a.is_empty()).then_some(a),
                MediaUpdate::Failed(_) => {}
            }
        });
    }

    /// Encerra a transmissão `sid` para todos.
    fn end_broadcast(&self, sid: u32, error: Option<String>) {
        let ended = self.mutate(|st| {
            let b = take_if(&mut st.broadcast, |b| b.sid == sid)?;
            st.notice = Some(error.unwrap_or_else(|| "Transmissão encerrada.".into()));
            let mut conns = Vec::new();
            let mut txs = Vec::new();
            for (id, v) in b.viewers {
                if let Some(c) = v.conn {
                    conns.push(c);
                }
                if let Some(l) = st.links.get(&id) {
                    txs.push(l.tx.clone());
                }
            }
            b.media.stop();
            // (v0.5.5) A tela do celular: o código nativo percebe o fim pelo controle e para.
            if b.device {
                ingest::end();
            }
            st.touch_control = false;
            Some((conns, txs))
        });
        // (v0.5.5) Nenhum toque sobra na tela do celular depois do fim da transmissão.
        self.release_touch(None);
        let Some((conns, txs)) = ended else { return };
        for tx in txs {
            send(&tx, &Msg::StreamStop { sid, reason: String::new() });
        }
        stop_later(conns);
    }

    /// Para a transmissão deste PC (botão "Parar").
    pub fn stop_outgoing(&self) {
        let sid = self.lock().broadcast.as_ref().map(|b| b.sid);
        if let Some(sid) = sid {
            self.end_broadcast(sid, None);
        }
    }

    // -----------------------------------------------------------------------
    // Lado de quem assiste
    // -----------------------------------------------------------------------

    fn on_offer(&self, link_id: u64, sid: u32, sdp: String) {
        let mut refuse: Option<(UnboundedSender<Frame>, &'static str)> = None;
        self.mutate(|st| {
            let Some(link) = st.links.get(&link_id) else { return };
            if !valid_sdp(&sdp) {
                refuse = Some((link.tx.clone(), "Oferta de transmissão inválida."));
                return;
            }
            let key = link.peer.public_key.clone();
            // (v0.5.8) A oferta pode chegar pela sessão nova do mesmo amigo antes de a antiga
            // terminar (reconexão rápida). Isso não é "outro amigo": a sessão nova assume.
            // Só a mesma chave pública (sessão autenticada) assume; sessão desconhecida nunca.
            let same_friend = |cur: &Incoming| st.links.get(&cur.link_id).is_some_and(|l| l.peer.public_key == key);
            let (rejoin, offer) = match &st.incoming {
                Some(cur) if cur.link_id != link_id && same_friend(cur) && cur.sid == sid => {
                    // Estava assistindo (ou pediu para voltar): o player reabre sozinho.
                    (cur.phase == WatchPhase::Watching || cur.rejoin_pending, cur.offer.wrapping_add(1))
                }
                // Outro amigo está transmitindo para você agora: recusa.
                Some(cur) if cur.link_id != link_id && cur.phase != WatchPhase::Left => {
                    refuse = Some((link.tx.clone(), "O amigo já está assistindo outra transmissão."));
                    return;
                }
                // O mesmo amigo mandou uma oferta nova (você pediu para voltar, ou ele reconvidou).
                Some(cur) if cur.link_id == link_id && cur.sid == sid => {
                    (cur.rejoin_pending || cur.phase == WatchPhase::Watching, cur.offer.wrapping_add(1))
                }
                Some(cur) => (false, cur.offer.wrapping_add(1)),
                None => (false, 1),
            };
            // (v0.4.3) Oferta da mesma transmissão e do mesmo amigo que estávamos assistindo antes
            // de a conexão cair: abre o player sozinho, sem pedir "Assistir" de novo.
            let resumed = st.resume_hint.as_ref().is_some_and(|(k, s)| *k == key && *s == sid);
            if resumed {
                st.resume_hint = None;
            }
            let rejoin = rejoin || resumed;
            st.incoming = Some(Incoming { link_id, sid, sdp: Some(sdp), phase: WatchPhase::Offered, rejoin_pending: false, rejoin, offer });
            st.notice = None;
        });
        if let Some((tx, reason)) = refuse {
            send(&tx, &Msg::StreamLeave { sid, reason: reason.into() });
        }
    }

    /// Quem transmite encerrou para todos.
    fn on_stop(&self, link_id: u64, sid: u32, reason: String) {
        self.mutate(|st| {
            // Quem transmite encerrou de vez: não há mais nada a retomar.
            if st.resume_hint.as_ref().is_some_and(|(_, s)| *s == sid) {
                st.resume_hint = None;
            }
            if st.incoming.as_ref().map(|i| (i.link_id, i.sid)) != Some((link_id, sid)) {
                return;
            }
            st.incoming = None;
            let peer = st.links.get(&link_id).map(|l| l.peer.display()).unwrap_or_default();
            st.notice = Some(if reason.is_empty() { format!("{peer} encerrou a transmissão.") } else { reason });
        });
    }

    /// O usuário clicou em "Assistir": entrega a oferta ao player.
    pub fn viewer_offer(&self, sid: u32) -> Result<ViewerOffer, String> {
        let cfg = self.net_config();
        let offer = self.mutate(|st| {
            let inc = st.incoming.as_mut().filter(|i| i.sid == sid).ok_or("Esta transmissão não está mais disponível.")?;
            let sdp = inc.sdp.clone().ok_or("Esta oferta já foi usada. Clique em \"Voltar à transmissão\".")?;
            inc.phase = WatchPhase::Watching;
            inc.rejoin = false;
            let link = st.links.get(&inc.link_id).ok_or("O amigo não está mais conectado.")?;
            Ok::<_, String>(ViewerOffer { sid, sdp, peer: link.peer.display(), route: link.route, ice_servers: Vec::new() })
        })?;
        let mut ice = Vec::new();
        if !cfg.stun_servers.is_empty() {
            ice.push(IceServerView { urls: cfg.stun_servers.clone(), username: None, credential: None });
        }
        for t in cfg.turn_servers {
            ice.push(IceServerView { urls: t.urls, username: Some(t.username), credential: Some(t.credential) });
        }
        Ok(ViewerOffer { ice_servers: ice, ..offer })
    }

    pub fn viewer_answer(&self, sid: u32, sdp: &str) -> Result<(), String> {
        if !valid_sdp(sdp) {
            return Err("Resposta do player inválida.".into());
        }
        let mut st = self.lock();
        let link_id = st.incoming.as_ref().filter(|i| i.sid == sid).map(|i| i.link_id).ok_or("Esta transmissão não está mais disponível.")?;
        let tx = st.links.get(&link_id).map(|l| l.tx.clone()).ok_or("O amigo não está mais conectado.")?;
        // A oferta só vale para uma conexão.
        if let Some(i) = st.incoming.as_mut() {
            i.sdp = None;
        }
        drop(st);
        send(&tx, &Msg::StreamAnswer { sid, sdp: sdp.to_owned() });
        Ok(())
    }

    /// Sair do player (ou recusar). A transmissão continua e dá para voltar.
    pub fn viewer_leave(&self, sid: u32, reason: Option<String>) {
        let tx = self.mutate(|st| {
            let inc = st.incoming.as_mut().filter(|i| i.sid == sid)?;
            inc.phase = WatchPhase::Left;
            inc.sdp = None;
            inc.rejoin = false;
            inc.rejoin_pending = false;
            let link_id = inc.link_id;
            st.links.get(&link_id).map(|l| l.tx.clone())
        });
        if let Some(tx) = tx {
            send(&tx, &Msg::StreamLeave { sid, reason: reason.map(|r| short(&r)).unwrap_or_default() });
        }
    }

    /// "Voltar à transmissão": pede uma conexão nova a quem transmite.
    pub fn viewer_rejoin(&self, sid: u32) -> Result<(), String> {
        let tx = self.mutate(|st| {
            let inc = st.incoming.as_mut().filter(|i| i.sid == sid).ok_or("Esta transmissão terminou.")?;
            inc.rejoin_pending = true;
            let link_id = inc.link_id;
            st.links.get(&link_id).map(|l| l.tx.clone()).ok_or("O amigo não está mais conectado.".to_string())
        })?;
        send(&tx, &Msg::StreamJoin { sid });
        Ok(())
    }

    /// Fecha o aviso "Fulano está transmitindo" depois de sair.
    pub fn viewer_dismiss(&self, sid: u32) {
        self.mutate(|st| {
            take_if(&mut st.incoming, |i| i.sid == sid && i.phase == WatchPhase::Left);
        });
    }

    pub fn clear_notice(&self) {
        self.mutate(|st| st.notice = None);
    }
}

fn take_if<T>(slot: &mut Option<T>, f: impl FnOnce(&T) -> bool) -> Option<T> {
    if slot.as_ref().is_some_and(f) {
        slot.take()
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn stream_snapshot(svc: State<'_, Arc<StreamService>>) -> StreamSnapshot {
    svc.snapshot()
}

#[tauri::command]
pub async fn stream_sources(svc: State<'_, Arc<StreamService>>) -> Result<SourceList, String> {
    let svc = svc.inner().clone();
    // A lista consulta o Windows (janelas, processos): fora da thread da interface.
    tokio::task::spawn_blocking(move || svc.sources()).await.map_err(|e| e.to_string())
}

/// `audio` (v0.6.0) é opcional: sem ele vale o padrão da fonte (só o som da janela, ou o do PC
/// inteiro na tela inteira).
#[tauri::command]
pub async fn stream_start(
    svc: State<'_, Arc<StreamService>>,
    source: CaptureSource,
    link_ids: Vec<u64>,
    audio: Option<audio_target::AudioChoice>,
) -> Result<(), String> {
    let svc = svc.inner().clone();
    svc.start_with_audio(source, link_ids, audio).await
}

/// (v0.6.0) Apps abertos com janela, para a escolha "Som de outro app" (nomes dos executáveis,
/// sem repetir).
#[tauri::command]
pub async fn stream_audio_apps(svc: State<'_, Arc<StreamService>>) -> Result<Vec<String>, String> {
    let svc = svc.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut names: Vec<String> = svc.sources().windows.into_iter().map(|w| w.process).filter(|p| audio_target::valid_exe(p).is_some()).collect();
        names.sort_by_key(|n| n.to_ascii_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        names
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stream_invite(svc: State<'_, Arc<StreamService>>, link_id: u64) -> Result<(), String> {
    let svc = svc.inner().clone();
    svc.invite(link_id).await
}

#[tauri::command]
pub fn stream_stop(svc: State<'_, Arc<StreamService>>) {
    svc.stop_outgoing();
}

#[tauri::command]
pub fn stream_viewer_offer(svc: State<'_, Arc<StreamService>>, sid: u32) -> Result<ViewerOffer, String> {
    svc.viewer_offer(sid)
}

#[tauri::command]
pub fn stream_viewer_answer(svc: State<'_, Arc<StreamService>>, sid: u32, sdp: String) -> Result<(), String> {
    svc.viewer_answer(sid, &sdp)
}

#[tauri::command]
pub fn stream_viewer_leave(svc: State<'_, Arc<StreamService>>, sid: u32, reason: Option<String>) {
    svc.viewer_leave(sid, reason);
}

#[tauri::command]
pub fn stream_viewer_rejoin(svc: State<'_, Arc<StreamService>>, sid: u32) -> Result<(), String> {
    svc.viewer_rejoin(sid)
}

#[tauri::command]
pub fn stream_viewer_dismiss(svc: State<'_, Arc<StreamService>>, sid: u32) {
    svc.viewer_dismiss(sid);
}

/// (v0.5.5) Libera ou bloqueia o mouse de quem assiste na tela deste celular.
#[tauri::command]
pub fn stream_touch_control(svc: State<'_, Arc<StreamService>>, enabled: bool) -> Result<(), String> {
    svc.set_touch_control(enabled)
}

/// (v0.5.5) Diagnóstico do mouse do PC: quantos toques chegaram e quantos o Android executou.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TouchDiag {
    /// Toques validados que saíram do Rust para o executor.
    pub received: u64,
    /// Toques que o executor nativo aceitou.
    pub executed: u64,
    /// Último erro do executor (por exemplo, Acessibilidade desligada).
    pub last_error: Option<String>,
}

#[tauri::command]
pub fn touch_diag(svc: State<'_, Arc<StreamService>>) -> TouchDiag {
    #[cfg(mobile)]
    let (executed, last_error) = tauri_plugin_pta_controller::touch_status();
    #[cfg(not(mobile))]
    let (executed, last_error) = (0u64, None::<String>);
    TouchDiag { received: svc.touch_received.load(std::sync::atomic::Ordering::Relaxed), executed, last_error }
}

/// (v0.5.5) Qualidade da transmissão: automática, rede local ou Internet.
#[tauri::command]
pub fn stream_profile(svc: State<'_, Arc<StreamService>>, profile: RouteProfile) -> Result<(), String> {
    svc.set_profile(profile)
}

#[tauri::command]
pub fn stream_clear_notice(svc: State<'_, Arc<StreamService>>) {
    svc.clear_notice();
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_tv;
