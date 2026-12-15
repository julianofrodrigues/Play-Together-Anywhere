//! (v0.5.6) Modo controle direto: o app do celular vira um controle do PC só com o QR Code do botão
//! **Conectar Controle Celular**, sem identidade (Nick#ID), sem convite e sem sala de amigo.
//!
//! É o mesmo caminho da página do controle no navegador (`controller/controller.js`): um WebSocket
//! para `ws://<ip>:<porta>/ws` do PC com o token do QR Code, pacotes binários de 16 bytes
//! (`protocol.rs`) e as mesmas mensagens do hub (`welcome`, `slot`, `mode`, `kicked`, `error`).
//! O PC não muda nada: para ele este aparelho é um celular pareado por QR Code.
//!
//! Por que pelo Rust e não pela WebView: o WebSocket continua vivo com a tela apagada ou o app em
//! segundo plano (Foreground Service da sessão de controle), a manete física lida pelo código
//! nativo vai direto daqui (`send_native_input`), e o Nagle fica desligado (cada pacote sai na
//! hora, sem esperar o anterior ser confirmado).
//!
//! ## Segurança
//! - Só aceita o formato exato do QR Code do PC (`http://<IPv4>:<porta>/?t=<token>`), com o token
//!   em hexadecimal, e só para endereços da rede local (privados, link-local, CGNAT/VPN e o próprio
//!   aparelho). Um QR Code qualquer não faz o app conectar a um servidor da Internet.
//! - O token é a credencial do PC (vale 10 minutos, `PAIRING_TTL`); o PC continua decidindo tudo
//!   (sala cheia, expiração, desconectar o aparelho).
//! - Depois do `welcome`, a reconexão automática usa só a chave de retomada que o PC entregou.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::{watch, Notify};

use crate::controllers::MODE_REASON_XINPUT_FULL;
use crate::protocol::{InputPacket, PadState, FLAG_DINPUT, PACKET_LEN};
use crate::transport::{from_tungstenite, Channel, Frame};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const WELCOME_TIMEOUT: Duration = Duration::from_secs(5);
/// O PC derruba quem fica 5 s mudo (`IDLE_TIMEOUT` do servidor): o último estado vai a cada 1 s.
const HEARTBEAT: Duration = Duration::from_secs(1);
/// Reconexões automáticas seguidas (Wi-Fi que piscou) antes de desistir.
const MAX_RETRIES: u32 = 5;
const RETRY_DELAY: Duration = Duration::from_millis(800);
const MAX_URL_LEN: usize = 512;
const TOKEN_MIN: usize = 16;
const TOKEN_MAX: usize = 128;

/// PC de destino, já validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: Ipv4Addr,
    pub port: u16,
    pub token: String,
}

/// Endereços aceitos: rede local (10/8, 172.16/12, 192.168/16), link-local, CGNAT/VPN (100.64/10,
/// usado por Tailscale e afins) e o próprio aparelho.
fn lan_address(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private() || ip.is_link_local() || ip.is_loopback() || (o[0] == 100 && (o[1] & 0xC0) == 64)
}

/// Lê o texto do QR Code do PC (`http://192.168.0.10:47800/?t=<token>`).
pub fn parse_pairing_url(text: &str) -> Result<Target, String> {
    let bad = || "Este QR Code não é o do botão \"Conectar Controle Celular\" do Play Together Anywhere no PC.".to_string();
    let s = text.trim();
    if s.is_empty() || s.len() > MAX_URL_LEN {
        return Err(bad());
    }
    let rest = s.strip_prefix("http://").ok_or_else(bad)?;
    let (authority, tail) = rest.split_once('/').ok_or_else(bad)?;
    let (host, port) = authority.rsplit_once(':').ok_or_else(bad)?;
    let host: Ipv4Addr = host.parse().map_err(|_| bad())?;
    let port: u16 = port.parse().map_err(|_| bad())?;
    if port == 0 {
        return Err(bad());
    }
    let query = tail.strip_prefix('?').ok_or_else(bad)?;
    let token = query.split('&').find_map(|kv| kv.strip_prefix("t=")).ok_or_else(bad)?;
    if !(TOKEN_MIN..=TOKEN_MAX).contains(&token.len()) || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    if !lan_address(host) {
        return Err("O QR Code aponta para um endereço fora da rede local. Por segurança, o modo controle só conecta a PCs da sua rede.".into());
    }
    Ok(Target { host, port, token: token.to_owned() })
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Idle,
    Connecting,
    Connected,
    /// A conexão caiu e o app está voltando sozinho (mesmo slot, pela chave de retomada).
    Reconnecting,
    Error,
    Ended,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PadLinkStatus {
    pub phase: Phase,
    /// Endereço do PC (`192.168.0.10`).
    pub host: Option<String>,
    pub slot: Option<u8>,
    pub message: Option<String>,
    /// O PC pôs este aparelho em D-Input (XInput do Windows cheio), como em `friend.rs`.
    pub forced_dinput: bool,
    /// Muda a cada aviso de modo do PC.
    pub mode_notice: u32,
}

impl PadLinkStatus {
    fn idle() -> Self {
        Self { phase: Phase::Idle, host: None, slot: None, message: None, forced_dinput: false, mode_notice: 0 }
    }

    fn host_mode(&mut self, mode: Option<&str>, reason: Option<&str>) {
        let Some(reason) = reason else { return };
        self.forced_dinput = reason == MODE_REASON_XINPUT_FULL && mode == Some("dinput");
        self.mode_notice = self.mode_notice.wrapping_add(1);
    }
}

/// Mensagens do PC (as mesmas que a página do controle recebe). Tipos desconhecidos são ignorados.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
enum HostMsg {
    Welcome {
        slot: u8,
        resume: String,
        #[serde(default)]
        mode: Option<String>,
        #[serde(default)]
        reason: Option<String>,
    },
    Slot {
        slot: u8,
    },
    Mode {
        mode: String,
        #[serde(default)]
        reason: Option<String>,
    },
    Kicked {
        reason: String,
    },
    Error {
        #[serde(default)]
        code: String,
        message: String,
    },
}

enum Credential {
    Token(String),
    Resume(String),
}

enum Ended {
    /// Fim definitivo (desconectado pelo PC, recusado, saiu).
    Final(Phase, String),
    /// A rede caiu: dá para voltar com a chave de retomada.
    Dropped(String),
}

struct Session {
    id: u64,
    cancel: Arc<Notify>,
    input: watch::Sender<Vec<u8>>,
}

struct LState {
    status: PadLinkStatus,
    session: Option<Session>,
    next_id: u64,
}

type Listener = Box<dyn Fn(PadLinkStatus) + Send + Sync>;

pub struct PadLink {
    state: Mutex<LState>,
    listener: Mutex<Option<Listener>>,
    /// A manete física nativa está ligada: a entrada da tela é ignorada (como em `friend.rs`).
    native_priority: AtomicBool,
    /// Identificação deste aparelho no hub (a chave de retomada vale só para ela).
    client_id: String,
}

/// Pacote neutro já no modo pedido (o bit de modo vai em todo pacote; um neutro sem ele trocaria
/// o controle virtual de volta para XInput).
fn neutral(dinput: bool) -> Vec<u8> {
    InputPacket { flags: if dinput { FLAG_DINPUT } else { 0 }, state: PadState::default(), seq: 0 }.encode().to_vec()
}

fn ws_url(t: &Target, cred: &Credential, cid: &str, name: &str, dinput: bool) -> String {
    let mut q = url_pair("cid", cid);
    q.push('&');
    q.push_str(&url_pair("name", name));
    q.push_str(if dinput { "&mode=dinput" } else { "&mode=xinput" });
    match cred {
        Credential::Token(tok) => q.push_str(&format!("&t={tok}")),
        Credential::Resume(key) => {
            q.push('&');
            q.push_str(&url_pair("resume", key));
        }
    }
    format!("ws://{}:{}/ws?{q}", t.host, t.port)
}

/// `chave=valor` com o valor codificado para a URL (nome com espaço, acento ou emoji).
fn url_pair(key: &str, value: &str) -> String {
    let mut out = format!("{key}=");
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl PadLink {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(LState { status: PadLinkStatus::idle(), session: None, next_id: 1 }),
            listener: Mutex::new(None),
            native_priority: AtomicBool::new(false),
            client_id: format!("app-{:016x}", rand::random::<u64>()),
        })
    }

    pub fn set_listener(&self, f: impl Fn(PadLinkStatus) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
    }

    fn lock(&self) -> MutexGuard<'_, LState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn status(&self) -> PadLinkStatus {
        self.lock().status.clone()
    }

    fn publish(&self, status: PadLinkStatus) {
        if let Some(f) = self.listener.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            f(status);
        }
    }

    /// Muda o status só se a sessão `sid` ainda for a atual.
    fn update(&self, sid: u64, f: impl FnOnce(&mut PadLinkStatus)) {
        let snapshot = {
            let mut st = self.lock();
            if st.session.as_ref().map(|s| s.id) != Some(sid) {
                return;
            }
            f(&mut st.status);
            st.status.clone()
        };
        self.publish(snapshot);
    }

    /// Conecta ao PC do QR Code. Uma conexão anterior é encerrada antes.
    pub fn connect(self: &Arc<Self>, qr: &str, name: &str, dinput: bool) -> Result<(), String> {
        let target = parse_pairing_url(qr)?;
        let name: String = name.trim().chars().take(24).collect();
        let name = if name.is_empty() { "Controle (app)".to_owned() } else { name };
        let (input_tx, input_rx) = watch::channel(neutral(dinput));
        let cancel = Arc::new(Notify::new());
        let (sid, snapshot) = {
            let mut st = self.lock();
            if let Some(old) = st.session.take() {
                old.cancel.notify_one();
            }
            let sid = st.next_id;
            st.next_id += 1;
            st.session = Some(Session { id: sid, cancel: cancel.clone(), input: input_tx });
            st.status = PadLinkStatus {
                phase: Phase::Connecting,
                host: Some(target.host.to_string()),
                message: Some("Conectando ao PC…".into()),
                ..PadLinkStatus::idle()
            };
            (sid, st.status.clone())
        };
        self.native_priority.store(false, Ordering::Release);
        self.publish(snapshot);
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let (phase, message) = tokio::select! {
                r = me.run(sid, target, name, dinput, input_rx) => r,
                _ = cancel.notified() => (Phase::Ended, "Controle desconectado.".to_owned()),
            };
            let snapshot = {
                let mut st = me.lock();
                if st.session.as_ref().map(|s| s.id) != Some(sid) {
                    return;
                }
                st.session = None;
                st.status.phase = phase;
                st.status.message = Some(message);
                st.status.forced_dinput = false;
                st.status.clone()
            };
            me.publish(snapshot);
        });
        Ok(())
    }

    /// Encerra o modo controle (o slot fica livre no PC).
    pub fn leave(&self) {
        let snapshot = {
            let mut st = self.lock();
            if let Some(s) = st.session.take() {
                s.cancel.notify_one();
            }
            st.status = PadLinkStatus { message: Some("Controle desconectado.".into()), phase: Phase::Ended, ..PadLinkStatus::idle() };
            st.status.clone()
        };
        self.native_priority.store(false, Ordering::Release);
        self.publish(snapshot);
    }

    // No Desktop não há manete nativa: estes dois só são chamados no celular (`connect_native_pad`).
    #[cfg_attr(not(mobile), allow(dead_code))]
    pub fn active(&self) -> bool {
        self.lock().session.is_some()
    }

    fn send_input(&self, bytes: Vec<u8>) -> Result<(), String> {
        if bytes.len() != PACKET_LEN || InputPacket::decode(&bytes).is_err() {
            return Err("Pacote de entrada inválido.".into());
        }
        if let Some(s) = self.lock().session.as_ref() {
            let _ = s.input.send(bytes);
        }
        Ok(())
    }

    /// Toque na tela ou Gamepad API. Ignorada enquanto a manete física nativa tiver a prioridade.
    pub fn send_ui_input(&self, bytes: Vec<u8>) -> Result<(), String> {
        if self.native_priority.load(Ordering::Acquire) {
            return Ok(());
        }
        self.send_input(bytes)
    }

    /// Manete física lida pelo código nativo. Sem sessão, não faz nada.
    #[cfg_attr(not(mobile), allow(dead_code))]
    pub fn send_native_input(&self, connected: bool, bytes: Vec<u8>) {
        if !self.active() {
            return;
        }
        let _ = self.send_input(bytes);
        self.native_priority.store(connected, Ordering::Release);
    }

    async fn open(target: &Target, url: String) -> Result<Channel, String> {
        let attempt = tokio_tungstenite::connect_async_with_config(url, None, true);
        match tokio::time::timeout(CONNECT_TIMEOUT, attempt).await {
            Ok(Ok((ws, _))) => Ok(from_tungstenite(ws)),
            _ => Err(format!(
                "O PC {}:{} não respondeu. Confira se o celular e o PC estão na mesma rede Wi-Fi e se o Play Together Anywhere está aberto no PC.",
                target.host, target.port
            )),
        }
    }

    /// Conecta, espera o `welcome` e atende a sessão. Reconecta sozinho se a rede cair.
    async fn run(&self, sid: u64, target: Target, name: String, dinput: bool, mut input: watch::Receiver<Vec<u8>>) -> (Phase, String) {
        let mut cred = Credential::Token(target.token.clone());
        let mut retries = 0u32;
        loop {
            let url = ws_url(&target, &cred, &self.client_id, &name, dinput);
            let ended = match Self::open(&target, url).await {
                Ok(ch) => self.serve(sid, ch, &mut input, &mut cred, &mut retries).await,
                Err(m) => match cred {
                    Credential::Token(_) => Ended::Final(Phase::Error, m),
                    Credential::Resume(_) => Ended::Dropped(m),
                },
            };
            match ended {
                Ended::Final(phase, m) => return (phase, m),
                Ended::Dropped(m) => {
                    if !matches!(cred, Credential::Resume(_)) || retries >= MAX_RETRIES {
                        return (Phase::Error, m);
                    }
                    retries += 1;
                    self.update(sid, |s| {
                        s.phase = Phase::Reconnecting;
                        s.message = Some(format!("A conexão caiu. Voltando… (tentativa {retries} de {MAX_RETRIES})"));
                    });
                    tokio::time::sleep(RETRY_DELAY).await;
                }
            }
        }
    }

    async fn serve(&self, sid: u64, mut ch: Channel, input: &mut watch::Receiver<Vec<u8>>, cred: &mut Credential, retries: &mut u32) -> Ended {
        // 1. Primeira mensagem: `welcome` (entrou) ou `error` (token vencido, sala cheia…).
        let first = tokio::time::timeout(WELCOME_TIMEOUT, ch.rx.recv()).await;
        let Ok(Some(Frame::Text(text))) = first else {
            return match cred {
                Credential::Token(_) => Ended::Final(Phase::Error, "O PC não respondeu a tempo.".into()),
                Credential::Resume(_) => Ended::Dropped("O PC não respondeu a tempo.".into()),
            };
        };
        match serde_json::from_str::<HostMsg>(&text) {
            Ok(HostMsg::Welcome { slot, resume, mode, reason }) => {
                *cred = Credential::Resume(resume);
                *retries = 0;
                self.update(sid, |s| {
                    s.phase = Phase::Connected;
                    s.slot = Some(slot);
                    s.host_mode(mode.as_deref(), reason.as_deref());
                    s.message = Some("Conectado pela rede local.".into());
                });
            }
            Ok(HostMsg::Error { code, message }) => {
                let message = if code == "bad-credential" && matches!(cred, Credential::Resume(_)) {
                    "O PC não reconheceu mais este controle. Leia o QR Code de novo.".to_owned()
                } else {
                    message
                };
                return Ended::Final(Phase::Error, message);
            }
            _ => return Ended::Final(Phase::Error, "Resposta inesperada do PC.".into()),
        }

        // 2. Sessão: o estado do controle a cada mudança e a cada segundo.
        let mut beat = tokio::time::interval(HEARTBEAT);
        loop {
            tokio::select! {
                _ = beat.tick() => {
                    let last = input.borrow().clone();
                    if ch.tx.send(Frame::Binary(last)).is_err() {
                        return Ended::Dropped("A conexão com o PC caiu.".into());
                    }
                }
                changed = input.changed() => {
                    if changed.is_err() {
                        return Ended::Final(Phase::Ended, "Controle desconectado.".into());
                    }
                    let last = input.borrow_and_update().clone();
                    if ch.tx.send(Frame::Binary(last)).is_err() {
                        return Ended::Dropped("A conexão com o PC caiu.".into());
                    }
                }
                frame = ch.rx.recv() => match frame {
                    Some(Frame::Text(t)) => match serde_json::from_str::<HostMsg>(&t) {
                        Ok(HostMsg::Slot { slot }) => self.update(sid, |s| s.slot = Some(slot)),
                        Ok(HostMsg::Mode { mode, reason: Some(reason) }) => {
                            self.update(sid, |s| s.host_mode(Some(&mode), Some(&reason)))
                        }
                        Ok(HostMsg::Kicked { reason }) => return Ended::Final(Phase::Ended, reason),
                        _ => {}
                    },
                    Some(Frame::Binary(_)) => {}
                    None => return Ended::Dropped("A conexão com o PC caiu.".into()),
                },
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn pad_link_connect(link: State<'_, Arc<PadLink>>, qr: String, name: String, dinput: bool) -> Result<(), String> {
    link.connect(&qr, &name, dinput)
}

#[tauri::command]
pub fn pad_link_leave(link: State<'_, Arc<PadLink>>) {
    link.leave();
}

#[tauri::command]
pub fn pad_link_input(link: State<'_, Arc<PadLink>>, packet: Vec<u8>) -> Result<(), String> {
    link.send_ui_input(packet)
}

#[tauri::command]
pub fn pad_link_status(link: State<'_, Arc<PadLink>>) -> PadLinkStatus {
    link.status()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::Hub;
    use crate::gamepad::MockBackend;
    use crate::identity::test_identity;
    use crate::peers::PeerService;
    use crate::protocol::buttons;
    use crate::server::LocalServer;
    use crate::trust::TrustStore;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn the_pc_qr_code_is_parsed() {
        let t = parse_pairing_url(&format!("http://192.168.0.10:47800/?t={TOKEN}")).unwrap();
        assert_eq!(t, Target { host: Ipv4Addr::new(192, 168, 0, 10), port: 47800, token: TOKEN.into() });
        // Espaços em volta (colado à mão) e outros parâmetros são tolerados.
        assert!(parse_pairing_url(&format!("  http://10.0.0.5:5000/?x=1&t={TOKEN}\n")).is_ok());
        assert!(parse_pairing_url(&format!("http://172.20.1.2:1/?t={TOKEN}")).is_ok());
        assert!(parse_pairing_url(&format!("http://100.101.102.103:47800/?t={TOKEN}")).is_ok(), "VPN (CGNAT)");
    }

    #[test]
    fn other_qr_codes_and_internet_addresses_are_refused() {
        let ok = format!("?t={TOKEN}");
        for bad in [
            String::new(),
            format!("pta1:abc"),
            format!("https://192.168.0.10:47800/{ok}"),
            format!("http://192.168.0.10/{ok}"),
            format!("http://192.168.0.10:0/{ok}"),
            format!("http://192.168.0.10:99999/{ok}"),
            format!("http://pc.local:47800/{ok}"),
            "http://192.168.0.10:47800/?t=curto".to_string(),
            "http://192.168.0.10:47800/?t=zzzzzzzzzzzzzzzzzzzzzzzz".to_string(),
            format!("http://192.168.0.10:47800/?t={TOKEN}%27;--"),
            format!("http://192.168.0.10:47800/?t={}", "a".repeat(600)),
        ] {
            assert!(parse_pairing_url(&bad).is_err(), "{bad}");
        }
        let e = parse_pairing_url(&format!("http://8.8.8.8:47800/{ok}")).unwrap_err();
        assert!(e.contains("fora da rede local"), "{e}");
        assert!(parse_pairing_url(&format!("http://100.128.0.1:47800/{ok}")).is_err(), "fora do 100.64/10");
    }

    #[test]
    fn the_websocket_url_encodes_the_name_and_carries_the_mode() {
        let t = Target { host: Ipv4Addr::new(192, 168, 0, 10), port: 47800, token: TOKEN.into() };
        let url = ws_url(&t, &Credential::Token(TOKEN.into()), "app-1", "Ana & Bia 🎮", true);
        assert_eq!(url, format!("ws://192.168.0.10:47800/ws?cid=app-1&name=Ana%20%26%20Bia%20%F0%9F%8E%AE&mode=dinput&t={TOKEN}"));
        let url = ws_url(&t, &Credential::Resume("k/1".into()), "app-1", "x", false);
        assert!(url.ends_with("&mode=xinput&resume=k%2F1"), "{url}");
        assert_eq!(InputPacket::decode(&neutral(true)).unwrap().flags, FLAG_DINPUT);
        assert_eq!(InputPacket::decode(&neutral(false)).unwrap().flags, 0);
    }

    #[test]
    fn host_messages_are_read_and_unknown_ones_ignored() {
        let w: HostMsg = serde_json::from_str(r#"{"type":"welcome","slot":2,"resume":"r","padError":null,"mode":"dinput","reason":"xinputFull"}"#).unwrap();
        assert_eq!(w, HostMsg::Welcome { slot: 2, resume: "r".into(), mode: Some("dinput".into()), reason: Some("xinputFull".into()) });
        assert!(serde_json::from_str::<HostMsg>(r#"{"type":"surprise"}"#).is_err());
        let mut s = PadLinkStatus::idle();
        s.host_mode(Some("dinput"), Some(MODE_REASON_XINPUT_FULL));
        assert!(s.forced_dinput);
        s.host_mode(Some("xinput"), Some("xinputRestored"));
        assert!(!s.forced_dinput);
        assert_eq!(s.mode_notice, 2);
        s.host_mode(Some("dinput"), None);
        assert_eq!(s.mode_notice, 2, "sem motivo nada muda");
    }

    fn start_pc() -> (LocalServer, Arc<Hub>, Arc<MockBackend>) {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let peers = PeerService::new(test_identity("Host"), hub.clone(), Arc::new(TrustStore::in_memory()), None);
        (LocalServer::start(hub.clone(), peers), hub, backend)
    }

    fn wait(what: &str, mut ok: impl FnMut() -> bool) {
        for _ in 0..300 {
            if ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("tempo esgotado esperando: {what}");
    }

    fn packet(b: u16) -> Vec<u8> {
        InputPacket { flags: 0, state: PadState { buttons: b, ..Default::default() }, seq: 1 }.encode().to_vec()
    }

    /// Ponta a ponta com o servidor real do PC: entra só com o QR Code (sem identidade nem sala),
    /// os botões chegam ao controle virtual, e "Desconectar" no PC encerra o modo controle.
    #[test]
    fn controller_mode_works_with_only_the_qr_code() {
        let (server, hub, backend) = start_pc();
        let port = server.port().unwrap();
        let token = hub.start_pairing();
        let link = PadLink::new();
        let qr = format!("http://127.0.0.1:{port}/?t={token}");
        link.connect(&qr, "Tablet", false).unwrap();
        wait("conectado", || link.status().phase == Phase::Connected);
        assert_eq!(link.status().slot, Some(1));
        assert_eq!(hub.snapshot().slots[0].device.as_ref().unwrap().name, "Tablet");

        link.send_ui_input(packet(buttons::A | buttons::DPAD_UP)).unwrap();
        wait("botão no controle virtual", || backend.handles().first().map(|h| h.state().buttons) == Some(buttons::A | buttons::DPAD_UP));

        // Manete física nativa tem prioridade sobre a tela.
        link.send_native_input(true, packet(buttons::B));
        wait("manete física", || backend.handles()[0].state().buttons == buttons::B);
        link.send_ui_input(packet(buttons::X)).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(backend.handles()[0].state().buttons, buttons::B, "a tela é ignorada");

        let cid = hub.snapshot().slots[0].device.as_ref().unwrap().id.clone();
        assert!(hub.disconnect(&cid));
        wait("desconectado pelo PC", || link.status().phase == Phase::Ended);
        assert!(!link.active());
    }

    #[test]
    fn an_expired_qr_code_shows_the_pc_message_and_leave_frees_the_slot() {
        let (server, hub, _) = start_pc();
        let port = server.port().unwrap();
        let _ = hub.start_pairing();
        let link = PadLink::new();
        link.connect(&format!("http://127.0.0.1:{port}/?t={TOKEN}"), "", false).unwrap();
        wait("erro", || link.status().phase == Phase::Error);
        assert!(link.status().message.unwrap().contains("QR Code"), "mensagem do PC");

        let token = hub.start_pairing();
        link.connect(&format!("http://127.0.0.1:{port}/?t={token}"), "", true).unwrap();
        wait("conectado", || link.status().phase == Phase::Connected);
        assert_eq!(hub.snapshot().slots[0].device.as_ref().unwrap().name, "Controle (app)");
        link.leave();
        wait("slot livre", || hub.snapshot().slots[0].device.is_none());
        assert_eq!(link.status().phase, Phase::Ended);
    }

    #[test]
    fn invalid_packets_are_rejected_and_nothing_is_sent_without_a_session() {
        let link = PadLink::new();
        assert!(link.send_ui_input(vec![1, 2, 3]).is_err());
        assert!(link.send_ui_input(packet(buttons::A)).is_ok(), "sem sessão: ignorado sem erro");
        link.send_native_input(true, packet(buttons::A));
        assert!(!link.native_priority.load(Ordering::Acquire), "sem sessão a manete não toma a prioridade");
        assert!(link.connect("pta1:abc", "x", false).is_err());
        assert_eq!(link.status().phase, Phase::Idle);
    }
}
