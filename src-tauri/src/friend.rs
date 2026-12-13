//! Entrar na sala de um amigo, lado do cliente (v0.3.0).
//!
//! Ordem de tentativa ao usar um convite:
//! 1. **LAN Direta.** Pergunta por UDP broadcast se o PC do convite está na
//!    mesma rede (`discovery.rs`). Se responder, conecta por WebSocket direto
//!    no IP local, sem passar pela Internet.
//! 2. **Internet P2P.** Senão, e se o convite traz a oferta WebRTC, o app gera
//!    uma resposta (código curto) que o amigo envia ao dono do PC. Ao colar o
//!    código, os dois PCs se conectam usando STUN (e TURN, se configurado).
//!
//! Nos dois casos o diálogo assinado de `auth.rs` roda por cima: o cliente só
//! confia no host se a chave pública bater com a do convite.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use tauri::State;
use tokio::sync::{watch, Notify};
use webrtc::peer_connection::RTCPeerConnection;

use crate::auth::{self, invite_hint, invite_proof, new_nonce, valid_nonce, Msg, PeerId};
use crate::controllers::LinkKind;
use crate::discovery::{self, Probe, DISCOVERY_PORT};
use crate::identity::IdentityService;
use crate::invite::{self, encode_answer};
use crate::protocol::{InputPacket, PACKET_LEN};
use crate::rtc::{ClientRtc, NetConfig};
use crate::stream::{Role, StreamService};
use crate::transport::{from_tungstenite, Channel, Frame};
use crate::trust::{KnownHost, TrustStore};

const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(2000);
const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RTC_SETUP_TIMEOUT: Duration = Duration::from_secs(20);
/// Quanto esperar o dono do PC colar o código de resposta.
const ANSWER_WAIT: Duration = Duration::from_secs(5 * 60);
const REPLY_TIMEOUT: Duration = Duration::from_secs(10);
/// Inclui o tempo que o dono do PC tem para decidir.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(150);
const HEARTBEAT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Idle,
    Discovering,
    Connecting,
    /// Conexão pela Internet: aguardando o dono do PC colar o código de resposta.
    AwaitingHost,
    WaitingApproval,
    Connected,
    Rejected,
    Error,
    Ended,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClientStatus {
    pub phase: Phase,
    pub route: Option<LinkKind>,
    /// Nick#ID do dono da sala.
    pub host: Option<String>,
    pub slot: Option<u8>,
    pub message: Option<String>,
    /// Código que o amigo envia ao dono do PC (só na conexão pela Internet).
    pub answer_code: Option<String>,
    /// (v0.5.5) O PC do dono da sala pôs este aparelho em D-Input porque o XInput do Windows
    /// estava cheio. O app abre o controle direto no layout D-Input (sem gravar a preferência).
    pub forced_dinput: bool,
    /// (v0.5.5) Conta os avisos de modo do PC. Muda a cada aviso, mesmo com `forced_dinput`
    /// igual, para o app voltar ao D-Input se o usuário trocou para XInput com o XInput cheio.
    pub mode_notice: u32,
}

impl ClientStatus {
    fn idle() -> Self {
        Self {
            phase: Phase::Idle,
            route: None,
            host: None,
            slot: None,
            message: None,
            answer_code: None,
            forced_dinput: false,
            mode_notice: 0,
        }
    }

    /// (v0.5.5) Aplica um aviso de modo do PC (`reason` de `welcome`/`mode`). Sem motivo, nada muda.
    fn host_mode(&mut self, mode: Option<&str>, reason: Option<&str>) {
        let Some(reason) = reason else { return };
        self.forced_dinput = reason == crate::controllers::MODE_REASON_XINPUT_FULL && mode == Some("dinput");
        self.mode_notice = self.mode_notice.wrapping_add(1);
    }
}

/// (v0.5.5) O que o dono da sala respondeu ao aceitar: slot e o aviso de modo, se houver.
struct Welcomed {
    slot: u8,
    mode: Option<String>,
    reason: Option<String>,
}

struct Target {
    host: PeerId,
    /// Ausente na reconexão de um par confiável.
    token: Option<String>,
    offer: Option<String>,
}

enum Outcome {
    Ended(String),
    Rejected(String),
    Failed(String),
}

struct SessionHandle {
    id: u64,
    cancel: Arc<Notify>,
    input: watch::Sender<Vec<u8>>,
}

struct CState {
    status: ClientStatus,
    session: Option<SessionHandle>,
    next_id: u64,
}

type Listener = Box<dyn Fn(ClientStatus) + Send + Sync>;

pub struct FriendClient {
    identity: Arc<IdentityService>,
    trust: Arc<TrustStore>,
    net_path: Option<PathBuf>,
    discovery_port: u16,
    discovery_timeout: Duration,
    state: Mutex<CState>,
    listener: Mutex<Option<Listener>>,
    /// Só nos testes: configuração de rede fixa (sem STUN).
    net_override: Mutex<Option<NetConfig>>,
    /// Transmissão de tela com o dono da sala (v0.4.0).
    stream: Mutex<Option<Arc<StreamService>>>,
    /// (v0.5.2) Celular: há uma manete física lida pelo código nativo (Android InputManager /
    /// iOS GameController). Enquanto estiver ligado, a entrada vinda da interface (toque ou Gamepad
    /// API) é ignorada: a manete física tem 100% da prioridade. No Desktop fica sempre desligado.
    native_priority: AtomicBool,
}

/// Fecha a conexão WebRTC quando a sessão termina por qualquer caminho.
struct CloseOnDrop(Arc<RTCPeerConnection>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        let pc = self.0.clone();
        tauri::async_runtime::spawn(async move {
            let _ = pc.close().await;
        });
    }
}

#[derive(Debug)]
pub enum HandshakeFail {
    Rejected(String),
    Failed(String),
}

fn failed(s: &str) -> HandshakeFail {
    HandshakeFail::Failed(s.to_owned())
}

fn neutral_packet() -> Vec<u8> {
    InputPacket { flags: 0, state: Default::default(), seq: 0 }.encode().to_vec()
}

async fn recv_msg(ch: &mut Channel, within: Duration) -> Result<Msg, HandshakeFail> {
    let fut = async {
        loop {
            match ch.rx.recv().await {
                Some(Frame::Text(t)) if t.len() <= 4096 => {
                    return serde_json::from_str(&t).map_err(|_| failed("Resposta inválida do PC."));
                }
                Some(Frame::Text(_)) => return Err(failed("Resposta inválida do PC.")),
                Some(Frame::Binary(_)) => continue,
                None => return Err(failed("O PC encerrou a conexão.")),
            }
        }
    };
    tokio::time::timeout(within, fut).await.map_err(|_| failed("O PC não respondeu a tempo."))?
}

/// Diálogo assinado do lado do cliente. Devolve o slot ao ser aceito.
/// `on_pending` é chamado quando o PC mostrou o cartão ao dono e espera a decisão.
pub async fn client_handshake(
    identity: &IdentityService,
    ch: &mut Channel,
    expected_host: &PeerId,
    token: Option<&str>,
    on_pending: impl FnMut(),
) -> Result<u8, HandshakeFail> {
    client_handshake_welcome(identity, ch, expected_host, token, on_pending).await.map(|w| w.slot)
}

/// (v0.5.5) Igual a `client_handshake`, devolvendo também o aviso de modo do `welcome`.
async fn client_handshake_welcome(
    identity: &IdentityService,
    ch: &mut Channel,
    expected_host: &PeerId,
    token: Option<&str>,
    mut on_pending: impl FnMut(),
) -> Result<Welcomed, HandshakeFail> {
    let me = identity
        .get()
        .map_err(|e| HandshakeFail::Failed(e.to_string()))?
        .ok_or_else(|| failed("Crie sua identidade antes de entrar na sala de um amigo."))?;
    let me = PeerId::from(&me);

    let client_nonce = new_nonce();
    ch.tx.send(Frame::Text(json(&Msg::Hello { client_nonce: client_nonce.clone() }))).map_err(|_| failed("Conexão encerrada."))?;

    let Msg::Challenge { nonce, host, signature } = recv_msg(ch, REPLY_TIMEOUT).await? else {
        return Err(failed("Resposta inesperada do PC."));
    };
    // A chave precisa ser a do convite: impede que outro PC se passe pelo host.
    if host.public_key != expected_host.public_key || !valid_nonce(&nonce) || !auth::verify_host(&client_nonce, &nonce, &host, &signature) {
        return Err(failed("O PC que respondeu não é o do convite (identidade não confere)."));
    }

    let proof = token.map(|t| invite_proof(t, &nonce)).unwrap_or_default();
    let signature = identity
        .sign(&auth::join_message(&nonce, &proof, &me))
        .map_err(|e| HandshakeFail::Failed(e.to_string()))?;
    ch.tx
        .send(Frame::Text(json(&Msg::JoinRequest { id: me, proof, signature })))
        .map_err(|_| failed("Conexão encerrada."))?;

    let deadline = tokio::time::Instant::now() + APPROVAL_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match recv_msg(ch, left).await? {
            Msg::Pending => on_pending(),
            Msg::Welcome { slot, mode, reason, .. } => return Ok(Welcomed { slot, mode, reason }),
            Msg::Rejected { reason } => return Err(HandshakeFail::Rejected(reason)),
            Msg::Error { message, .. } => return Err(HandshakeFail::Failed(message)),
            _ => {}
        }
    }
}

fn json(m: &Msg) -> String {
    serde_json::to_string(m).unwrap_or_default()
}

impl FriendClient {
    pub fn new(identity: Arc<IdentityService>, trust: Arc<TrustStore>, net_path: Option<PathBuf>) -> Arc<Self> {
        Self::with_discovery(identity, trust, net_path, DISCOVERY_PORT, DISCOVERY_TIMEOUT)
    }

    pub fn with_discovery(
        identity: Arc<IdentityService>,
        trust: Arc<TrustStore>,
        net_path: Option<PathBuf>,
        discovery_port: u16,
        discovery_timeout: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            identity,
            trust,
            net_path,
            discovery_port,
            discovery_timeout,
            state: Mutex::new(CState { status: ClientStatus::idle(), session: None, next_id: 1 }),
            listener: Mutex::new(None),
            net_override: Mutex::new(None),
            stream: Mutex::new(None),
            native_priority: AtomicBool::new(false),
        })
    }

    /// Liga a transmissão de tela à sessão com o dono da sala.
    pub fn set_stream(&self, svc: Arc<StreamService>) {
        *self.stream.lock().unwrap_or_else(|p| p.into_inner()) = Some(svc);
    }

    /// Testes: sem STUN (dois pares no mesmo PC).
    #[cfg(test)]
    pub fn offline_mode(&self) {
        *self.net_override.lock().unwrap() = Some(NetConfig { stun_servers: vec![], turn_servers: vec![] });
    }

    pub fn set_listener(&self, f: impl Fn(ClientStatus) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
    }

    fn lock(&self) -> MutexGuard<'_, CState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn status(&self) -> ClientStatus {
        self.lock().status.clone()
    }

    /// Atualiza o estado, mas só se a sessão `sid` ainda é a atual.
    fn update(&self, sid: u64, f: impl FnOnce(&mut ClientStatus)) {
        let snap = {
            let mut st = self.lock();
            if st.session.as_ref().map(|s| s.id) != Some(sid) {
                return;
            }
            f(&mut st.status);
            st.status.clone()
        };
        if let Some(l) = self.listener.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            l(snap);
        }
    }

    fn net_config(&self) -> NetConfig {
        if let Some(cfg) = self.net_override.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            return cfg;
        }
        self.net_path.as_deref().map(NetConfig::load).unwrap_or_default()
    }

    pub fn hosts(&self) -> Vec<KnownHost> {
        self.trust.hosts()
    }

    pub fn forget_host(&self, public_key: &str) -> Result<bool, String> {
        self.trust.forget_host(public_key).map_err(|e| e.to_string())
    }

    /// Entra com um link de convite.
    pub fn join(self: &Arc<Self>, link: &str) -> Result<(), String> {
        let inv = invite::decode(link).map_err(|e| e.to_string())?;
        self.start(Target { host: inv.h, token: Some(inv.t), offer: inv.o })
    }

    /// Reconecta, sem convite, a uma sala que já aceitou este Nick#ID como confiável.
    /// Só funciona na mesma rede local.
    pub fn reconnect(self: &Arc<Self>, public_key: &str) -> Result<(), String> {
        let host = self
            .trust
            .hosts()
            .into_iter()
            .find(|h| h.id.public_key == public_key)
            .ok_or("Sala desconhecida.")?;
        self.start(Target { host: host.id, token: None, offer: None })
    }

    fn start(self: &Arc<Self>, target: Target) -> Result<(), String> {
        // Falha cedo se ainda não existe identidade.
        match self.identity.get() {
            Ok(Some(_)) => {}
            Ok(None) => return Err(crate::identity::IdentityError::Missing.to_string()),
            Err(e) => return Err(e.to_string()),
        }
        let (sid, cancel, input_rx) = {
            let mut st = self.lock();
            if st.session.is_some() {
                return Err("Você já está conectando ou conectado a uma sala. Saia primeiro.".into());
            }
            let sid = st.next_id;
            st.next_id += 1;
            let cancel = Arc::new(Notify::new());
            let (input_tx, input_rx) = watch::channel(neutral_packet());
            st.session = Some(SessionHandle { id: sid, cancel: cancel.clone(), input: input_tx });
            st.status = ClientStatus {
                phase: Phase::Discovering,
                route: None,
                host: Some(target.host.display()),
                slot: None,
                message: Some("Procurando o PC na rede local…".into()),
                ..ClientStatus::idle()
            };
            (sid, cancel, input_rx)
        };
        self.update(sid, |_| {});

        let me = self.clone();
        // Os comandos síncronos do Tauri não rodam dentro de um runtime Tokio.
        tauri::async_runtime::spawn(async move {
            let outcome = tokio::select! {
                o = me.run(sid, target, input_rx) => o,
                _ = cancel.notified() => Outcome::Ended("Você saiu da sala.".into()),
            };
            me.finish(sid, outcome);
        });
        Ok(())
    }

    fn finish(&self, sid: u64, outcome: Outcome) {
        let (phase, message) = match outcome {
            Outcome::Ended(m) => (Phase::Ended, m),
            Outcome::Rejected(m) => (Phase::Rejected, m),
            Outcome::Failed(m) => (Phase::Error, m),
        };
        self.update(sid, |s| {
            s.phase = phase;
            s.message = Some(message);
            s.slot = None;
            s.answer_code = None;
            // (v0.5.5) Fora da sala, o app volta ao layout que o usuário escolheu.
            s.forced_dinput = false;
        });
        let mut st = self.lock();
        if st.session.as_ref().map(|s| s.id) == Some(sid) {
            st.session = None;
        }
    }

    /// Sai da sala (ou cancela a tentativa).
    pub fn leave(&self) {
        let cancel = self.lock().session.as_ref().map(|s| s.cancel.clone());
        if let Some(c) = cancel {
            c.notify_one();
        }
    }

    /// Último estado do controle (pacote de 16 bytes do protocolo). Pacotes inválidos são recusados.
    pub fn send_input(&self, bytes: Vec<u8>) -> Result<(), String> {
        if bytes.len() != PACKET_LEN || InputPacket::decode(&bytes).is_err() {
            return Err("Pacote de entrada inválido.".into());
        }
        if let Some(s) = self.lock().session.as_ref() {
            let _ = s.input.send(bytes);
        }
        Ok(())
    }

    /// (v0.5.2) Entrada vinda da interface (toque na tela ou Gamepad API). Ignorada, sem erro,
    /// enquanto a manete física nativa tiver a prioridade.
    pub fn send_ui_input(&self, bytes: Vec<u8>) -> Result<(), String> {
        if self.native_priority.load(Ordering::Acquire) {
            return Ok(());
        }
        self.send_input(bytes)
    }

    /// (v0.5.2) Entrada da manete física lida pelo código nativo do celular. `connected` liga ou
    /// desliga a prioridade sobre a interface. Ao desconectar, o pacote enviado deve ser neutro: a
    /// sessão (e o slot P1-P4) continua a mesma, só a origem da entrada muda.
    pub fn send_native_input(&self, connected: bool, bytes: Vec<u8>) -> Result<(), String> {
        let result = self.send_input(bytes);
        self.native_priority.store(connected, Ordering::Release);
        result
    }

    async fn run(&self, sid: u64, target: Target, mut input: watch::Receiver<Vec<u8>>) -> Outcome {
        let hint = target.token.as_deref().map(invite_hint);
        let probe = Probe { pta: 1, hint: hint.clone(), host_key: target.token.is_none().then(|| target.host.public_key.clone()) };

        // 1. LAN Direta.
        let (port, timeout, key) = (self.discovery_port, self.discovery_timeout, target.host.public_key.clone());
        let found = tokio::task::spawn_blocking(move || discovery::probe(port, &probe, &key, timeout)).await.ok().flatten();

        let mut ch: Option<Channel> = None;
        let mut route = LinkKind::Lan;
        let mut _guard: Option<CloseOnDrop> = None;
        if let Some(f) = found {
            self.update(sid, |s| {
                s.phase = Phase::Connecting;
                s.route = Some(LinkKind::Lan);
                s.message = Some(format!("PC encontrado na rede local ({}). Conectando…", f.addr.ip()));
            });
            let url = format!("ws://{}/peer", f.addr);
            if let Ok(Ok((ws, _))) = tokio::time::timeout(WS_CONNECT_TIMEOUT, tokio_tungstenite::connect_async(url)).await {
                ch = Some(from_tungstenite(ws));
            }
        }

        // 2. Internet P2P.
        if ch.is_none() {
            let (Some(offer), Some(hint)) = (target.offer.as_deref(), hint.as_deref()) else {
                return Outcome::Failed(if target.token.is_none() {
                    "Não encontrei o PC na rede local. Peça um novo convite para entrar pela Internet.".into()
                } else {
                    "Não encontrei o PC na rede local e este convite não permite conexão pela Internet (o PC do seu amigo não alcançou os servidores STUN).".into()
                });
            };
            route = LinkKind::Internet;
            self.update(sid, |s| {
                s.phase = Phase::Connecting;
                s.route = Some(LinkKind::Internet);
                s.message = Some("PC fora da rede local. Preparando conexão pela Internet…".into());
            });
            let cfg = self.net_config();
            let rtc = match tokio::time::timeout(RTC_SETUP_TIMEOUT, ClientRtc::answer(&cfg, offer)).await {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => return Outcome::Failed(e.to_string()),
                Err(_) => return Outcome::Failed("Tempo esgotado ao preparar a conexão pela Internet.".into()),
            };
            _guard = Some(CloseOnDrop(rtc.peer_connection()));
            let code = encode_answer(hint, &rtc.answer);
            self.update(sid, |s| {
                s.phase = Phase::AwaitingHost;
                s.answer_code = Some(code);
                s.message = Some("Envie o código de resposta ao dono do PC e peça para ele colá-lo no app.".into());
            });
            match tokio::time::timeout(ANSWER_WAIT, rtc.opened).await {
                Ok(Ok(c)) => ch = Some(c),
                Ok(Err(_)) => return Outcome::Failed("A conexão pela Internet foi interrompida.".into()),
                Err(_) => return Outcome::Failed("O dono do PC não colou o código a tempo, ou a conexão pela Internet não se completou. Peça um novo convite.".into()),
            }
            self.update(sid, |s| s.answer_code = None);
        }
        let Some(mut ch) = ch else { return Outcome::Failed("Falha ao conectar.".into()) };

        // 3. Diálogo assinado e aprovação.
        self.update(sid, |s| {
            s.phase = Phase::Connecting;
            s.message = Some("Identificando-se com o seu Nick#ID…".into());
        });
        let welcomed = match client_handshake_welcome(&self.identity, &mut ch, &target.host, target.token.as_deref(), || {
            self.update(sid, |s| {
                s.phase = Phase::WaitingApproval;
                s.message = Some("Aguardando o dono do PC aceitar a sua entrada…".into());
            })
        })
        .await
        {
            Ok(s) => s,
            Err(HandshakeFail::Rejected(r)) => return Outcome::Rejected(r),
            Err(HandshakeFail::Failed(m)) => return Outcome::Failed(m),
        };
        let _ = self.trust.remember_host(&target.host);
        self.update(sid, |s| {
            s.phase = Phase::Connected;
            s.route = Some(route);
            s.slot = Some(welcomed.slot);
            // (v0.5.5) XInput cheio no PC do dono da sala: o app já abre em D-Input.
            s.host_mode(welcomed.mode.as_deref(), welcomed.reason.as_deref());
            s.message = Some(match route {
                LinkKind::Lan => "Conectado pela rede local (LAN Direta).".into(),
                LinkKind::Internet => "Conectado pela Internet (P2P).".into(),
            });
        });

        // O dono da sala pode transmitir a tela dele para cá, ou assistir a nossa.
        // O guard desfaz o registro quando a sessão termina por qualquer caminho.
        let stream = self.stream.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let stream_link = stream.as_ref().map(|s| s.register(target.host.clone(), route, Role::Guest, ch.tx.clone(), None));

        // 4. Sessão: reenvia o último estado do controle a cada mudança e a cada segundo.
        let mut beat = tokio::time::interval(HEARTBEAT);
        loop {
            tokio::select! {
                _ = beat.tick() => {
                    let last = input.borrow().clone();
                    if ch.tx.send(Frame::Binary(last)).is_err() {
                        return Outcome::Ended("A conexão com o PC caiu.".into());
                    }
                }
                changed = input.changed() => {
                    if changed.is_err() { return Outcome::Ended("Sessão encerrada.".into()); }
                    let last = input.borrow_and_update().clone();
                    if ch.tx.send(Frame::Binary(last)).is_err() {
                        return Outcome::Ended("A conexão com o PC caiu.".into());
                    }
                }
                frame = ch.rx.recv() => match frame {
                    Some(Frame::Text(t)) => match serde_json::from_str::<Msg>(&t) {
                        Ok(Msg::Slot { slot }) => self.update(sid, |s| s.slot = Some(slot)),
                        // (v0.5.5) Só os avisos com motivo mudam o layout do app.
                        Ok(Msg::Mode { mode, reason: Some(reason), .. }) => {
                            self.update(sid, |s| s.host_mode(Some(&mode), Some(&reason)))
                        }
                        Ok(Msg::Kicked { reason }) => return Outcome::Ended(reason),
                        Ok(
                            m @ (Msg::StreamOffer { .. }
                            | Msg::StreamAnswer { .. }
                            | Msg::StreamStop { .. }
                            | Msg::StreamLeave { .. }
                            | Msg::StreamJoin { .. }),
                        ) => {
                            if let (Some(s), Some(l)) = (&stream, &stream_link) {
                                s.on_message(l.id, m);
                            }
                        }
                        _ => {}
                    },
                    Some(Frame::Binary(_)) => {}
                    None => return Outcome::Ended("O PC encerrou a conexão.".into()),
                },
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn friend_join(client: State<'_, Arc<FriendClient>>, link: String) -> Result<(), String> {
    client.join(&link)
}

#[tauri::command]
pub fn friend_reconnect(client: State<'_, Arc<FriendClient>>, public_key: String) -> Result<(), String> {
    client.reconnect(&public_key)
}

#[tauri::command]
pub fn friend_leave(client: State<'_, Arc<FriendClient>>) {
    client.leave();
}

#[tauri::command]
pub fn friend_input(client: State<'_, Arc<FriendClient>>, packet: Vec<u8>) -> Result<(), String> {
    client.send_ui_input(packet)
}

#[tauri::command]
pub fn friend_status(client: State<'_, Arc<FriendClient>>) -> ClientStatus {
    client.status()
}

#[tauri::command]
pub fn friend_hosts(client: State<'_, Arc<FriendClient>>) -> Vec<KnownHost> {
    client.hosts()
}

#[tauri::command]
pub fn friend_forget_host(client: State<'_, Arc<FriendClient>>, public_key: String) -> Result<bool, String> {
    client.forget_host(&public_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::Hub;
    use crate::discovery::DiscoveryResponder;
    use crate::gamepad::MockBackend;
    use crate::identity::test_identity;
    use crate::peers::PeerService;
    use crate::protocol::{buttons, PadState};
    use crate::server::LocalServer;

    /// (v0.5.5) Avisos de modo do PC no status que o app lê: XInput cheio liga `forced_dinput`,
    /// a volta ao XInput desliga, e sem motivo nada muda (confirmações normais de troca).
    #[test]
    fn host_mode_notices_drive_the_app_layout() {
        let mut s = ClientStatus::idle();
        s.host_mode(Some("xinput"), None);
        assert_eq!((s.forced_dinput, s.mode_notice), (false, 0));
        s.host_mode(Some("dinput"), Some("xinputFull"));
        assert_eq!((s.forced_dinput, s.mode_notice), (true, 1));
        // O mesmo aviso de novo (o usuário trocou para XInput) muda o contador.
        s.host_mode(Some("dinput"), Some("xinputFull"));
        assert_eq!((s.forced_dinput, s.mode_notice), (true, 2));
        s.host_mode(Some("xinput"), Some("xinputRestored"));
        assert!(!s.forced_dinput);
        // Motivo desconhecido (versão futura) não força nada.
        s.host_mode(Some("dinput"), Some("outro"));
        assert!(!s.forced_dinput);
        let json = serde_json::to_string(&ClientStatus::idle()).unwrap();
        assert!(json.contains(r#""forcedDinput":false"#) && json.contains(r#""modeNotice":0"#), "{json}");
    }

    struct Host {
        peers: Arc<PeerService>,
        hub: Arc<Hub>,
        backend: Arc<MockBackend>,
        _server: LocalServer,
        discovery: DiscoveryResponder,
    }

    fn host(nick: &str) -> Host {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let peers = PeerService::new(test_identity(nick), hub.clone(), Arc::new(TrustStore::in_memory()), None);
        peers.offline_mode();
        let server = LocalServer::start(hub.clone(), peers.clone());
        // Porta efêmera: os testes não disputam a porta 47810 com o app de verdade.
        let discovery = DiscoveryResponder::start(0, peers.clone()).unwrap();
        Host { peers, hub, backend, _server: server, discovery }
    }

    async fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
        for _ in 0..500 {
            if cond() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("tempo esgotado esperando: {what}");
    }

    async fn accept_next(h: &Host, trust: bool) {
        wait_for("pedido pendente", || !h.peers.snapshot().pending.is_empty()).await;
        let id = h.peers.snapshot().pending[0].id;
        h.peers.decide(id, true, trust).unwrap();
    }

    fn client(discovery_port: u16, timeout: Duration) -> Arc<FriendClient> {
        let c = FriendClient::with_discovery(test_identity("Ana"), Arc::new(TrustStore::in_memory()), None, discovery_port, timeout);
        c.offline_mode();
        c
    }

    fn pressed(b: u16) -> Vec<u8> {
        InputPacket { flags: 1, state: PadState { buttons: b, ..Default::default() }, seq: 0 }.encode().to_vec()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn same_network_connects_directly_over_lan() {
        let h = host("Host");
        let info = h.peers.create_invite().await.unwrap();
        let c = client(h.discovery.port(), Duration::from_secs(3));
        c.join(&info.link).unwrap();
        // Só uma sala por vez.
        assert!(c.join(&info.link).is_err());

        accept_next(&h, true).await;
        wait_for("conectado", || c.status().phase == Phase::Connected).await;
        let st = c.status();
        assert_eq!(st.route, Some(LinkKind::Lan));
        assert_eq!(st.slot, Some(1));
        assert!(st.message.unwrap().contains("LAN Direta"));
        assert_eq!(h.hub.snapshot().slots[0].device.as_ref().unwrap().link, LinkKind::Lan);

        c.send_input(pressed(buttons::B)).unwrap();
        wait_for("entrada no controle virtual", || {
            h.backend.handles().first().map(|p| p.state().buttons) == Some(buttons::B)
        })
        .await;
        assert!(c.send_input(vec![1, 2, 3]).is_err(), "pacote inválido é recusado");

        // (v0.5.2) Manete física nativa do celular: tem prioridade sobre a interface (toque).
        let slot_before = c.status().slot;
        c.send_native_input(true, pressed(buttons::X)).unwrap();
        c.send_ui_input(pressed(buttons::A)).unwrap();
        wait_for("manete nativa no controle virtual", || {
            h.backend.handles().first().map(|p| p.state().buttons) == Some(buttons::X)
        })
        .await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(
            h.backend.handles().first().map(|p| p.state().buttons),
            Some(buttons::X),
            "o toque não passa por cima da manete física"
        );
        // Manete desconectada: neutro, o toque volta a valer e o slot continua o mesmo.
        c.send_native_input(false, InputPacket { flags: 0, state: PadState::default(), seq: 0 }.encode().to_vec())
            .unwrap();
        c.send_ui_input(pressed(buttons::Y)).unwrap();
        wait_for("toque de volta", || h.backend.handles().first().map(|p| p.state().buttons) == Some(buttons::Y))
            .await;
        assert_eq!(c.status().slot, slot_before, "o slot não muda ao trocar manete por toque");

        // A sala fica na lista, e sair libera o slot.
        assert_eq!(c.hosts().len(), 1);
        c.leave();
        wait_for("encerrado", || c.status().phase == Phase::Ended).await;
        wait_for("slot livre", || h.hub.snapshot().slots[0].device.is_none()).await;

        // Marcado como confiável: reconecta sem convite e sem cartão, pela LAN.
        c.reconnect(&c.hosts()[0].id.public_key).unwrap();
        wait_for("reconectado", || c.status().phase == Phase::Connected).await;
        assert!(h.peers.snapshot().pending.is_empty());
        c.leave();
        wait_for("encerrado de novo", || c.status().phase == Phase::Ended).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn refused_friend_sees_the_reason() {
        let h = host("Host");
        let info = h.peers.create_invite().await.unwrap();
        let c = client(h.discovery.port(), Duration::from_secs(3));
        c.join(&info.link).unwrap();
        wait_for("pedido pendente", || !h.peers.snapshot().pending.is_empty()).await;
        wait_for("aguardando aprovação", || c.status().phase == Phase::WaitingApproval).await;
        let id = h.peers.snapshot().pending[0].id;
        h.peers.decide(id, false, false).unwrap();
        wait_for("recusado", || c.status().phase == Phase::Rejected).await;
        assert!(c.status().message.unwrap().contains("recusou"));
        // Depois do fim, dá para tentar de novo.
        c.join(&info.link).unwrap();
        c.leave();
        wait_for("cancelado", || c.status().phase == Phase::Ended).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn different_network_falls_back_to_internet_p2p() {
        let h = host("Host");
        let info = h.peers.create_invite().await.unwrap();
        assert!(info.internet, "o convite deve levar a oferta WebRTC");

        // Ninguém responde na porta de descoberta: o app do amigo não vê o PC na LAN.
        let closed = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let c = client(closed, Duration::from_millis(700));
        c.join(&info.link).unwrap();

        wait_for("código de resposta", || c.status().answer_code.is_some()).await;
        let st = c.status();
        assert_eq!((st.phase, st.route), (Phase::AwaitingHost, Some(LinkKind::Internet)));
        h.peers.submit_answer(&st.answer_code.unwrap()).await.unwrap();

        accept_next(&h, false).await;
        wait_for("conectado", || c.status().phase == Phase::Connected).await;
        let st = c.status();
        assert_eq!(st.route, Some(LinkKind::Internet));
        assert!(st.message.unwrap().contains("Internet"));
        assert_eq!(h.hub.snapshot().slots[0].device.as_ref().unwrap().link, LinkKind::Internet);
        assert!(st.answer_code.is_none(), "o código some depois de conectar");

        c.send_input(pressed(buttons::Y)).unwrap();
        wait_for("entrada pela Internet", || {
            h.backend.handles().first().map(|p| p.state().buttons) == Some(buttons::Y)
        })
        .await;

        c.leave();
        wait_for("encerrado", || c.status().phase == Phase::Ended).await;
        wait_for("slot livre", || h.hub.snapshot().slots[0].device.is_none()).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn without_lan_and_without_offer_the_friend_gets_a_clear_error() {
        // Convite sem oferta: PC sem acesso ao STUN.
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend));
        let peers = PeerService::new(test_identity("Host"), hub, Arc::new(TrustStore::in_memory()), None);
        // Sem STUN e sem aceitar candidatos locais: o convite não leva oferta WebRTC.
        peers.no_stun();
        let info = peers.create_invite().await.unwrap();
        assert!(!info.internet);
        let closed = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let c = client(closed, Duration::from_millis(500));
        c.join(&info.link).unwrap();
        wait_for("erro", || c.status().phase == Phase::Error).await;
        assert!(c.status().message.unwrap().contains("não permite conexão pela Internet"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bad_links_and_missing_identity_are_reported() {
        let h = host("Host");
        let c = client(h.discovery.port(), Duration::from_millis(300));
        assert!(c.join("http://exemplo").unwrap_err().contains("convite"));
        assert!(c.join("pta1:????").is_err());
        assert!(c.reconnect(&"ab".repeat(32)).is_err());
        assert_eq!(c.status().phase, Phase::Idle);

        let no_identity = FriendClient::with_discovery(
            Arc::new(IdentityService::new(Box::new(crate::identity::MemoryVault::default()))),
            Arc::new(TrustStore::in_memory()),
            None,
            h.discovery.port(),
            Duration::from_millis(300),
        );
        let info = h.peers.create_invite().await.unwrap();
        assert!(no_identity.join(&info.link).unwrap_err().contains("identidade"));
    }
}
