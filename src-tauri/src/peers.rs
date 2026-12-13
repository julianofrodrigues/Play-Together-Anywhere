//! Convites de amigos e aprovação por Nick#ID, lado do host (v0.3.0).
//!
//! Fluxo:
//! 1. O dono do PC cria um convite (`create_invite`): um link/QR Code com o
//!    Nick#ID dele, um token de uso único e, se houver acesso aos servidores
//!    STUN, a oferta WebRTC para a conexão pela Internet.
//! 2. O amigo abre o link no app dele. A conexão chega por WebSocket (LAN) ou
//!    pelo canal de dados WebRTC (Internet) e `handle_connection` roda o
//!    diálogo assinado de `auth.rs`.
//! 3. O Nick#ID do amigo aparece num cartão no PC com "Aceitar" e "Recusar".
//!    Se o amigo já está na lista de confiáveis, entra direto.
//! 4. Aceito, ele ocupa o próximo slot livre, como um celular, e seus pacotes
//!    de entrada vão para o controle virtual.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::oneshot;

use crate::auth::{self, invite_hint, invite_proof, new_nonce, valid_nonce, Msg, PeerId};
use crate::controllers::{Credential, Hub, JoinRequest, LinkKind};
use crate::discovery::{Probe, Reply, Responder};
use crate::gamepad::PadKind;
use crate::identity::IdentityService;
use crate::invite::{self, decode_answer, now_ms, InvitePayload};
use crate::rtc::{HostRtc, NetConfig};
use crate::stream::{Role, StreamService};
use crate::transport::{Channel, Frame};
use crate::trust::{TrustStore, TrustedPeer};

pub const INVITE_TTL: Duration = Duration::from_secs(10 * 60);
pub const MAX_INVITES: usize = 5;
pub const MAX_PENDING: usize = 8;
const MAX_HANDSHAKES: usize = 16;
/// Tempo para o amigo completar o diálogo assinado (antes de o dono ver o cartão).
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Tempo que o cartão "Aceitar / Recusar" fica esperando o dono do PC.
pub const DECISION_TIMEOUT: Duration = Duration::from_secs(120);
const RTC_SETUP_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CONTROL_LEN: usize = 4096;

struct Invite {
    expires: Instant,
    expires_at_ms: u64,
    rtc: Option<Arc<HostRtc>>,
}

struct Pending {
    id: u64,
    peer: PeerId,
    link: LinkKind,
    since_ms: u64,
    token: Option<String>,
    decision: Option<oneshot::Sender<Decision>>,
}

#[derive(Debug, Clone, Copy)]
struct Decision {
    accept: bool,
}

#[derive(Default)]
struct State_ {
    invites: HashMap<String, Invite>,
    pending: Vec<Pending>,
    next_id: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PendingView {
    pub id: u64,
    pub nick: String,
    pub tag: String,
    pub display_name: String,
    pub fingerprint: String,
    pub link: LinkKind,
    pub since: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InviteView {
    pub hint: String,
    pub expires_at: u64,
    pub internet: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PeersSnapshot {
    pub pending: Vec<PendingView>,
    pub invites: Vec<InviteView>,
    pub trusted: Vec<TrustedPeer>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteInfo {
    pub link: String,
    /// (v0.5.4) Sempre presente: o QR Code leva o link completo, a oferta comprimida ou, se
    /// nem assim couber, o convite só para a rede local (veja `qr_scope`). `None` só se a
    /// geração falhar.
    pub qr_svg: Option<String>,
    /// (v0.5.4) `full` = o QR Code vale para rede local e Internet; `lan` = só rede local
    /// (para a Internet, envie o link).
    pub qr_scope: invite::QrScope,
    pub hint: String,
    pub expires_at: u64,
    /// O convite leva uma oferta WebRTC (conexão pela Internet possível).
    pub internet: bool,
    /// O PC tem TURN configurado em `network.json`.
    pub turn: bool,
}

type Listener = Box<dyn Fn(PeersSnapshot) + Send + Sync>;

pub struct PeerService {
    identity: Arc<IdentityService>,
    hub: Arc<Hub>,
    trust: Arc<TrustStore>,
    net_path: Option<PathBuf>,
    ws_port: AtomicU16,
    handshakes: AtomicUsize,
    state: Mutex<State_>,
    listener: Mutex<Option<Listener>>,
    /// Só nos testes: configuração fixa e aceitar oferta sem candidato público (sem Internet).
    net_override: Mutex<Option<NetConfig>>,
    offline_offer_ok: AtomicBool,
    /// Transmissão de tela com os amigos conectados (v0.4.0).
    stream: Mutex<Option<Arc<StreamService>>>,
}

fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn has_public_candidate(sdp: &str) -> bool {
    sdp.contains(" typ srflx") || sdp.contains(" typ relay")
}

/// Contador de diálogos em andamento; limita conexões que ainda não provaram quem são.
struct HandshakeSlot<'a>(&'a AtomicUsize);

impl<'a> HandshakeSlot<'a> {
    fn acquire(counter: &'a AtomicUsize) -> Option<Self> {
        if counter.fetch_add(1, Ordering::SeqCst) >= MAX_HANDSHAKES {
            counter.fetch_sub(1, Ordering::SeqCst);
            None
        } else {
            Some(Self(counter))
        }
    }
}

impl Drop for HandshakeSlot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct AuthError {
    code: &'static str,
    message: &'static str,
}

fn auth_err(code: &'static str, message: &'static str) -> AuthError {
    AuthError { code, message }
}

fn send(ch: &Channel, m: &Msg) {
    if let Ok(t) = serde_json::to_string(m) {
        let _ = ch.tx.send(Frame::Text(t));
    }
}

fn send_error(ch: &Channel, e: &AuthError) {
    send(ch, &Msg::Error { code: e.code.into(), message: e.message.into() });
}

/// Próxima mensagem de controle. Quadros binários são ignorados; texto
/// grande demais ou que não é JSON válido encerra o diálogo.
async fn recv_msg(ch: &mut Channel) -> Result<Msg, AuthError> {
    loop {
        match ch.rx.recv().await {
            Some(Frame::Text(t)) if t.len() <= MAX_CONTROL_LEN => {
                return serde_json::from_str(&t).map_err(|_| auth_err("bad-message", "Mensagem inválida."));
            }
            Some(Frame::Text(_)) => return Err(auth_err("bad-message", "Mensagem grande demais.")),
            Some(Frame::Binary(_)) => continue,
            None => return Err(auth_err("closed", "Conexão encerrada.")),
        }
    }
}

impl PeerService {
    pub fn new(identity: Arc<IdentityService>, hub: Arc<Hub>, trust: Arc<TrustStore>, net_path: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            identity,
            hub,
            trust,
            net_path,
            ws_port: AtomicU16::new(0),
            handshakes: AtomicUsize::new(0),
            state: Mutex::new(State_::default()),
            listener: Mutex::new(None),
            net_override: Mutex::new(None),
            offline_offer_ok: AtomicBool::new(false),
            stream: Mutex::new(None),
        })
    }

    /// Liga a transmissão de tela às sessões dos amigos que entram na sala.
    pub fn set_stream(&self, svc: Arc<StreamService>) {
        *self.stream.lock().unwrap_or_else(|p| p.into_inner()) = Some(svc);
    }

    /// Testes: sem STUN (não depende da Internet), sem aceitar candidatos locais.
    #[cfg(test)]
    pub fn no_stun(&self) {
        *self.net_override.lock().unwrap() = Some(NetConfig { stun_servers: vec![], turn_servers: vec![] });
    }

    /// Testes: sem STUN e com oferta só de candidatos locais (dois pares no mesmo PC).
    #[cfg(test)]
    pub fn offline_mode(&self) {
        *self.net_override.lock().unwrap() = Some(NetConfig { stun_servers: vec![], turn_servers: vec![] });
        self.offline_offer_ok.store(true, Ordering::SeqCst);
    }

    pub fn set_listener(&self, f: impl Fn(PeersSnapshot) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
    }

    /// Porta do servidor LAN, para responder à descoberta.
    pub fn set_port(&self, port: u16) {
        self.ws_port.store(port, Ordering::SeqCst);
    }

    pub fn net_config(&self) -> NetConfig {
        if let Some(cfg) = self.net_override.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            return cfg;
        }
        self.net_path.as_deref().map(NetConfig::load).unwrap_or_default()
    }

    fn lock(&self) -> MutexGuard<'_, State_> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn snapshot_locked(&self, st: &State_) -> PeersSnapshot {
        let now = Instant::now();
        PeersSnapshot {
            pending: st
                .pending
                .iter()
                .map(|p| PendingView {
                    id: p.id,
                    nick: p.peer.nick.clone(),
                    tag: p.peer.tag.clone(),
                    display_name: p.peer.display(),
                    fingerprint: p.peer.fingerprint(),
                    link: p.link,
                    since: p.since_ms,
                })
                .collect(),
            invites: st
                .invites
                .iter()
                .filter(|(_, i)| i.expires > now)
                .map(|(t, i)| InviteView { hint: invite_hint(t), expires_at: i.expires_at_ms, internet: i.rtc.is_some() })
                .collect(),
            trusted: self.trust.peers(),
        }
    }

    pub fn snapshot(&self) -> PeersSnapshot {
        let st = self.lock();
        self.snapshot_locked(&st)
    }

    fn mutate<R>(&self, f: impl FnOnce(&mut State_) -> R) -> R {
        let (r, snap) = {
            let mut st = self.lock();
            let r = f(&mut st);
            (r, self.snapshot_locked(&st))
        };
        self.notify(snap);
        r
    }

    fn notify(&self, snap: PeersSnapshot) {
        if let Some(f) = self.listener.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            f(snap);
        }
    }

    /// Avisa o frontend (por exemplo, depois de mudar a lista de confiáveis).
    pub fn publish(&self) {
        self.notify(self.snapshot());
    }

    fn host_id(&self) -> Result<PeerId, String> {
        let me = self.identity.get().map_err(|e| e.to_string())?.ok_or_else(|| crate::identity::IdentityError::Missing.to_string())?;
        Ok(PeerId::from(&me))
    }

    /// Comandos síncronos do Tauri não rodam dentro de um runtime Tokio; por isso o runtime do Tauri.
    fn close_later(rtc: Arc<HostRtc>) {
        tauri::async_runtime::spawn(async move { rtc.close().await });
    }

    fn purge_expired(&self) {
        let dead: Vec<Arc<HostRtc>> = self.mutate(|st| {
            let now = Instant::now();
            let mut dead = Vec::new();
            st.invites.retain(|_, i| {
                let alive = i.expires > now;
                if !alive {
                    dead.extend(i.rtc.take());
                }
                alive
            });
            dead
        });
        dead.into_iter().for_each(Self::close_later);
    }

    // ----- convites -----

    pub async fn create_invite(self: &Arc<Self>) -> Result<InviteInfo, String> {
        let host = self.host_id()?;
        self.purge_expired();
        if self.lock().invites.len() >= MAX_INVITES {
            return Err("Há convites demais abertos. Cancele algum antes de criar outro.".into());
        }
        let token = new_nonce();
        let cfg = self.net_config();

        // A oferta WebRTC só vale a pena se o PC enxerga a Internet (candidato STUN/TURN).
        let mut rtc = match tokio::time::timeout(RTC_SETUP_TIMEOUT, HostRtc::new(&cfg)).await {
            Ok(Ok(r)) if has_public_candidate(&r.offer) || self.offline_offer_ok.load(Ordering::SeqCst) => Some(r),
            Ok(Ok(r)) => {
                r.close().await;
                None
            }
            _ => None,
        };
        let offer = rtc.as_ref().map(|r| r.offer.clone());
        let opened = rtc.as_mut().and_then(|r| r.opened.take());
        let rtc = rtc.map(Arc::new);

        let expires_at = now_ms() + INVITE_TTL.as_millis() as u64;
        let payload = InvitePayload { v: invite::VERSION, h: host, t: token.clone(), e: expires_at, o: offer, z: None };
        let link = invite::encode(&payload);
        // (v0.5.4) O link copiado continua completo; o QR Code usa a versão que cabe.
        let (qr_link, qr_scope) = invite::qr_text(&payload);
        let qr_svg = qrcode::QrCode::new(qr_link.as_bytes())
            .ok()
            .map(|q| q.render::<qrcode::render::svg::Color>().min_dimensions(256, 256).quiet_zone(true).build());

        self.mutate(|st| {
            st.invites.insert(
                token.clone(),
                Invite { expires: Instant::now() + INVITE_TTL, expires_at_ms: expires_at, rtc: rtc.clone() },
            );
        });

        if let (Some(opened), Some(rtc)) = (opened, rtc.clone()) {
            let me = self.clone();
            tokio::spawn(async move {
                if let Ok(Ok(ch)) = tokio::time::timeout(INVITE_TTL, opened).await {
                    me.handle_connection(ch, LinkKind::Internet).await;
                }
                rtc.close().await;
            });
        }

        Ok(InviteInfo {
            link,
            qr_svg,
            qr_scope,
            hint: invite_hint(&token),
            expires_at,
            internet: rtc.is_some(),
            turn: cfg.has_turn(),
        })
    }

    pub fn cancel_invite(&self, hint: &str) -> bool {
        let removed = self.mutate(|st| {
            let token = st.invites.keys().find(|t| invite_hint(t) == hint).cloned();
            token.and_then(|t| st.invites.remove(&t))
        });
        match removed {
            Some(inv) => {
                inv.rtc.map(Self::close_later);
                true
            }
            None => false,
        }
    }

    /// Recebe a resposta que o amigo mandou (conexão pela Internet).
    pub async fn submit_answer(&self, code: &str) -> Result<(), String> {
        let answer = decode_answer(code).map_err(|e| e.to_string())?;
        let rtc = {
            let st = self.lock();
            let now = Instant::now();
            st.invites
                .iter()
                .find(|(t, i)| i.expires > now && ct_eq(&invite_hint(t), &answer.k))
                .map(|(_, i)| i.rtc.clone())
        };
        let rtc = rtc
            .ok_or("Este código é de um convite que não existe mais. Crie um novo convite.")?
            .ok_or("Este convite não permite conexão pela Internet.")?;
        rtc.accept_answer(&answer.s).await.map_err(|e| e.to_string())
    }

    /// Valida o token pela prova e devolve o token inteiro.
    fn find_invite(&self, nonce: &str, proof: &str) -> Option<String> {
        let st = self.lock();
        let now = Instant::now();
        st.invites.iter().find(|(t, i)| i.expires > now && ct_eq(&invite_proof(t, nonce), proof)).map(|(t, _)| t.clone())
    }

    fn consume_invite(&self, token: &str, link: LinkKind) {
        let inv = self.mutate(|st| st.invites.remove(token));
        // Pela Internet a oferta é a própria conexão; só descarta se a conexão foi pela LAN.
        if let (Some(inv), LinkKind::Lan) = (inv, link) {
            inv.rtc.map(Self::close_later);
        }
    }

    // ----- aprovação -----

    pub fn decide(&self, id: u64, accept: bool, trust: bool) -> Result<(), String> {
        let (tx, peer) = self.mutate(|st| {
            let p = st.pending.iter_mut().find(|p| p.id == id)?;
            Some((p.decision.take()?, p.peer.clone()))
        })
        .ok_or("Esta solicitação não está mais pendente.")?;
        let mut result = Ok(());
        if accept && trust {
            if let Err(e) = self.trust.trust(&peer) {
                result = Err(format!("{} entrou, mas não foi possível salvá-lo como confiável: {e}", peer.display()));
            }
        }
        let _ = tx.send(Decision { accept });
        result
    }

    pub fn untrust(&self, public_key: &str) -> Result<bool, String> {
        let r = self.trust.untrust(public_key).map_err(|e| e.to_string())?;
        self.publish();
        Ok(r)
    }

    // ----- sessão -----

    /// Roda o diálogo assinado, a aprovação e, aceito, a sessão de entrada
    /// até a conexão cair. Chamado uma vez por conexão recebida.
    pub async fn handle_connection(self: Arc<Self>, mut ch: Channel, link: LinkKind) {
        let Some(slot) = HandshakeSlot::acquire(&self.handshakes) else {
            send_error(&ch, &auth_err("busy", "O PC está recebendo conexões demais. Tente de novo."));
            return;
        };
        let auth = tokio::time::timeout(HANDSHAKE_TIMEOUT, self.authenticate(&mut ch)).await;
        drop(slot);
        let (peer, token) = match auth {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => return send_error(&ch, &e),
            Err(_) => return send_error(&ch, &auth_err("timeout", "A conexão demorou demais para se identificar.")),
        };

        let trusted = self.trust.trusted(&peer);
        if trusted {
            self.trust.touch_peer(&peer.public_key);
        } else {
            match self.await_decision(&mut ch, &peer, link, token.clone()).await {
                Ok(true) => {}
                Ok(false) => return send(&ch, &Msg::Rejected { reason: "O dono do PC recusou a entrada.".into() }),
                Err(e) => return send_error(&ch, &e),
            }
        }
        if let Some(t) = &token {
            self.consume_invite(t, link);
        }

        let (tx, rx) = unbounded_channel();
        let req = JoinRequest {
            credential: Credential::Approved,
            client_id: format!("peer-{}", &peer.public_key[..32]),
            name: peer.display(),
            mode: PadKind::Xinput,
            link,
        };
        match self.hub.join(req, tx) {
            Ok(joined) => {
                // O amigo autenticado pode transmitir a tela dele para cá, ou assistir a nossa.
                let stream = self.stream.lock().unwrap_or_else(|p| p.into_inner()).clone();
                let guard = stream
                    .as_ref()
                    .map(|s| s.register(peer.clone(), link, Role::Host, ch.tx.clone(), Some(joined.conn_id)));
                let link_id = guard.as_ref().map(|g| g.id);
                let on_text = move |t: String| {
                    if let (Some(s), Some(id)) = (&stream, link_id) {
                        s.on_text(id, &t);
                    }
                };
                crate::server::serve_joined(ch, &self.hub, joined, rx, &on_text).await;
                drop(guard);
            }
            Err(e) => send(&ch, &Msg::Error { code: e.code().into(), message: e.to_string() }),
        }
    }

    /// Hello, challenge, joinRequest. Devolve quem é o amigo e o token do convite usado, se houve.
    async fn authenticate(&self, ch: &mut Channel) -> Result<(PeerId, Option<String>), AuthError> {
        let Msg::Hello { client_nonce } = recv_msg(ch).await? else {
            return Err(auth_err("bad-message", "Mensagem inesperada."));
        };
        if !valid_nonce(&client_nonce) {
            return Err(auth_err("bad-message", "Mensagem inválida."));
        }
        let host = self.host_id().map_err(|_| auth_err("no-identity", "O PC ainda não tem identidade."))?;
        let nonce = new_nonce();
        let signature = self
            .identity
            .sign(&auth::host_message(&client_nonce, &nonce, &host))
            .map_err(|_| auth_err("no-identity", "O PC não conseguiu assinar."))?;
        send(ch, &Msg::Challenge { nonce: nonce.clone(), host, signature });

        let Msg::JoinRequest { id, proof, signature } = recv_msg(ch).await? else {
            return Err(auth_err("bad-message", "Mensagem inesperada."));
        };
        if id.validate().is_err() {
            return Err(auth_err("bad-identity", "Nick#ID inválido."));
        }
        if !auth::verify_join(&nonce, &proof, &id, &signature) {
            return Err(auth_err("bad-signature", "A assinatura do Nick#ID não confere."));
        }
        if proof.is_empty() {
            // Sem convite: só pares confiáveis, que já provaram a chave acima.
            if self.trust.trusted(&id) {
                return Ok((id, None));
            }
            return Err(auth_err("invite-required", "Você precisa de um convite para entrar nesta sala."));
        }
        match self.find_invite(&nonce, &proof) {
            Some(token) => Ok((id, Some(token))),
            None => Err(auth_err("bad-invite", "Convite inválido, usado ou expirado. Peça um novo.")),
        }
    }

    /// Mostra o cartão no PC e espera. `Ok(true)` = aceito.
    async fn await_decision(
        &self,
        ch: &mut Channel,
        peer: &PeerId,
        link: LinkKind,
        token: Option<String>,
    ) -> Result<bool, AuthError> {
        let (tx, mut rx) = oneshot::channel();
        let id = self.mutate(|st| {
            if st.pending.len() >= MAX_PENDING {
                return Err(auth_err("busy", "Há solicitações demais esperando. Tente de novo em instantes."));
            }
            if st.pending.iter().any(|p| p.peer.public_key == peer.public_key || (token.is_some() && p.token == token)) {
                return Err(auth_err("busy", "Já existe uma solicitação sua ou deste convite esperando resposta."));
            }
            st.next_id += 1;
            let id = st.next_id;
            st.pending.push(Pending { id, peer: peer.clone(), link, since_ms: now_ms(), token: token.clone(), decision: Some(tx) });
            Ok(id)
        })?;
        send(ch, &Msg::Pending);

        let outcome = tokio::select! {
            d = &mut rx => d.map(|d| d.accept).map_err(|_| auth_err("closed", "A solicitação foi cancelada.")),
            _ = tokio::time::sleep(DECISION_TIMEOUT) => Err(auth_err("timeout", "O dono do PC não respondeu a tempo.")),
            // O amigo desistiu (fechou o app ou a conexão caiu).
            _ = async { while ch.rx.recv().await.is_some() {} } => Err(auth_err("closed", "Conexão encerrada.")),
        };
        self.mutate(|st| st.pending.retain(|p| p.id != id));
        outcome
    }
}

impl Responder for PeerService {
    fn answer(&self, probe: &Probe) -> Option<Reply> {
        let port = self.ws_port.load(Ordering::SeqCst);
        if port == 0 {
            return None;
        }
        let me = self.identity.get().ok().flatten()?;
        let wanted = {
            let st = self.lock();
            let now = Instant::now();
            let by_invite = probe
                .hint
                .as_deref()
                .is_some_and(|h| st.invites.iter().any(|(t, i)| i.expires > now && ct_eq(&invite_hint(t), h)));
            // Par confiável procurando a sala sem convite.
            let by_key = probe.host_key.as_deref() == Some(me.public_key.as_str()) && !self.trust.peers().is_empty();
            by_invite || by_key
        };
        wanted.then(|| Reply { pta: 1, key: me.public_key, port })
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn invite_create(peers: State<'_, Arc<PeerService>>) -> Result<InviteInfo, String> {
    let peers = peers.inner().clone();
    peers.create_invite().await
}

#[tauri::command]
pub fn invite_cancel(peers: State<'_, Arc<PeerService>>, hint: String) -> bool {
    peers.cancel_invite(&hint)
}

#[tauri::command]
pub async fn invite_submit_answer(peers: State<'_, Arc<PeerService>>, code: String) -> Result<(), String> {
    let peers = peers.inner().clone();
    peers.submit_answer(&code).await
}

#[tauri::command]
pub fn peers_snapshot(peers: State<'_, Arc<PeerService>>) -> PeersSnapshot {
    peers.snapshot()
}

#[tauri::command]
pub fn peer_decide(peers: State<'_, Arc<PeerService>>, id: u64, accept: bool, trust: bool) -> Result<(), String> {
    peers.decide(id, accept, trust)
}

#[tauri::command]
pub fn peer_untrust(peers: State<'_, Arc<PeerService>>, public_key: String) -> Result<bool, String> {
    peers.untrust(&public_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friend::{client_handshake, HandshakeFail};
    use crate::gamepad::MockBackend;
    use crate::identity::test_identity;
    use crate::protocol::{buttons, InputPacket, PadState};
    use crate::transport::memory_pair;

    struct Env {
        host: Arc<PeerService>,
        hub: Arc<Hub>,
        backend: Arc<MockBackend>,
    }

    fn env() -> Env {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let host = PeerService::new(test_identity("Host"), hub.clone(), Arc::new(TrustStore::in_memory()), None);
        // Sem STUN: os testes não dependem de Internet e não esperam timeouts de rede.
        *host.net_override.lock().unwrap() = Some(NetConfig { stun_servers: vec![], turn_servers: vec![] });
        Env { host, hub, backend }
    }

    async fn new_invite(e: &Env) -> InvitePayload {
        invite::decode(&e.host.create_invite().await.unwrap().link).unwrap()
    }

    /// Liga um canal em memória ao lado host e devolve o lado cliente.
    fn connect(e: &Env, link: LinkKind) -> Channel {
        let (client, server) = memory_pair();
        let host = e.host.clone();
        tokio::spawn(async move { host.handle_connection(server, link).await });
        client
    }

    async fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
        for _ in 0..250 {
            if cond() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("tempo esgotado esperando: {what}");
    }

    async fn pending_id(e: &Env) -> u64 {
        wait_for("pedido pendente", || !e.host.snapshot().pending.is_empty()).await;
        e.host.snapshot().pending[0].id
    }

    fn identity_of(svc: &IdentityService) -> PeerId {
        PeerId::from(&svc.get().unwrap().unwrap())
    }

    /// Faz o diálogo do cliente em outra tarefa e devolve o resultado com o canal.
    fn handshake(
        who: &Arc<IdentityService>,
        mut ch: Channel,
        host: &PeerId,
        token: Option<String>,
    ) -> tokio::task::JoinHandle<(Result<u8, HandshakeFail>, Channel)> {
        let who = who.clone();
        let host = host.clone();
        tokio::spawn(async move {
            let r = client_handshake(&who, &mut ch, &host, token.as_deref(), || {}).await;
            (r, ch)
        })
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn accepted_friend_gets_a_slot_and_input_reaches_the_pad() {
        let e = env();
        let inv = new_invite(&e).await;
        let ana = test_identity("Ana");
        let task = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone()));

        let id = pending_id(&e).await;
        let card = e.host.snapshot().pending[0].clone();
        assert_eq!(card.display_name, identity_of(&ana).display());
        assert_eq!(card.fingerprint, identity_of(&ana).fingerprint());
        assert_eq!(card.link, LinkKind::Lan);
        // Ainda não ocupa slot enquanto o dono não decide.
        assert!(e.hub.snapshot().slots.iter().all(|s| s.device.is_none()));

        e.host.decide(id, true, false).unwrap();
        let (slot, ch) = task.await.unwrap();
        assert_eq!(slot.unwrap(), 1);
        assert!(e.host.snapshot().pending.is_empty());

        let dev = e.hub.snapshot().slots[0].device.clone().unwrap();
        assert_eq!(dev.name, identity_of(&ana).display());
        assert_eq!((dev.method, dev.link), (crate::controllers::PairMethod::Friend, LinkKind::Lan));

        let packet = InputPacket { flags: 1, state: PadState { buttons: buttons::A, lt: 7, ..Default::default() }, seq: 1 };
        ch.tx.send(Frame::Binary(packet.encode().to_vec())).unwrap();
        wait_for("estado no controle virtual", || e.backend.handles().first().map(|h| h.state()) == Some(packet.state)).await;

        // Sem "confiar", e o convite foi usado: nada ficou salvo.
        assert!(e.host.snapshot().trusted.is_empty());
        assert!(e.host.snapshot().invites.is_empty(), "convite de uso único");

        // Fechar a conexão libera o slot e solta o controle virtual.
        drop(ch);
        wait_for("slot livre", || e.hub.snapshot().slots[0].device.is_none()).await;
        assert!(e.backend.plugged().is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn used_invite_cannot_be_reused() {
        let e = env();
        let inv = new_invite(&e).await;
        let (ana, bia) = (test_identity("Ana"), test_identity("Bia"));
        let t1 = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone()));
        let id = pending_id(&e).await;
        e.host.decide(id, true, false).unwrap();
        let (r, _keep) = t1.await.unwrap();
        r.unwrap();

        let (r, _) = handshake(&bia, connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone())).await.unwrap();
        assert!(matches!(r, Err(HandshakeFail::Failed(m)) if m.contains("Convite")), "segundo uso deve falhar");
        assert!(e.host.snapshot().pending.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn refused_friend_is_rejected_and_invite_stays_valid() {
        let e = env();
        let inv = new_invite(&e).await;
        let ana = test_identity("Ana");
        let t = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone()));
        let id = pending_id(&e).await;
        e.host.decide(id, false, true).unwrap();
        let (r, _) = t.await.unwrap();
        assert!(matches!(r, Err(HandshakeFail::Rejected(_))));
        assert!(e.hub.snapshot().slots.iter().all(|s| s.device.is_none()));
        // Recusar não confia, mesmo com a caixa marcada.
        assert!(e.host.snapshot().trusted.is_empty());
        assert_eq!(e.host.snapshot().invites.len(), 1);
        // A decisão só vale uma vez.
        assert!(e.host.decide(id, true, false).is_err());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn trusted_friend_reconnects_without_a_card_but_strangers_cannot() {
        let e = env();
        let inv = new_invite(&e).await;
        let ana = test_identity("Ana");
        let t = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone()));
        let id = pending_id(&e).await;
        e.host.decide(id, true, true).unwrap();
        let (r, ch) = t.await.unwrap();
        r.unwrap();
        assert_eq!(e.host.snapshot().trusted.len(), 1);
        drop(ch);
        wait_for("slot livre", || e.hub.snapshot().slots[0].device.is_none()).await;

        // Sem convite e sem cartão: entra direto.
        let (r, ch) = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, None).await.unwrap();
        assert_eq!(r.unwrap(), 1);
        assert!(e.host.snapshot().pending.is_empty());
        drop(ch);

        // Outra pessoa, sem convite: recusada com a mensagem certa.
        let bia = test_identity("Bia");
        let (r, _) = handshake(&bia, connect(&e, LinkKind::Lan), &inv.h, None).await.unwrap();
        assert!(matches!(r, Err(HandshakeFail::Failed(m)) if m.contains("convite")));

        // Remover da lista volta a exigir convite.
        assert!(e.host.untrust(&identity_of(&ana).public_key).unwrap());
        wait_for("slot livre", || e.hub.snapshot().slots[0].device.is_none()).await;
        let (r, _) = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, None).await.unwrap();
        assert!(matches!(r, Err(HandshakeFail::Failed(_))));
    }

    /// Diálogo manual, para forjar mensagens que o cliente de verdade não envia.
    async fn raw_challenge(ch: &mut Channel) -> (String, String, PeerId) {
        let client_nonce = new_nonce();
        ch.tx.send(Frame::Text(serde_json::to_string(&Msg::Hello { client_nonce: client_nonce.clone() }).unwrap())).unwrap();
        match tokio::time::timeout(Duration::from_secs(5), ch.rx.recv()).await.unwrap() {
            Some(Frame::Text(t)) => match serde_json::from_str::<Msg>(&t).unwrap() {
                Msg::Challenge { nonce, host, .. } => (client_nonce, nonce, host),
                other => panic!("esperava challenge, veio {other:?}"),
            },
            other => panic!("esperava texto, veio {other:?}"),
        }
    }

    async fn error_code(ch: &mut Channel) -> String {
        loop {
            match tokio::time::timeout(Duration::from_secs(5), ch.rx.recv()).await.expect("resposta") {
                Some(Frame::Text(t)) => {
                    if let Ok(Msg::Error { code, .. }) = serde_json::from_str::<Msg>(&t) {
                        return code;
                    }
                }
                Some(_) => {}
                None => panic!("conexão fechada sem mensagem de erro"),
            }
        }
    }

    fn join_msg(who: &IdentityService, nonce: &str, proof: &str, sign_with: &IdentityService) -> String {
        let id = identity_of(who);
        let signature = sign_with.sign(&auth::join_message(nonce, proof, &id)).unwrap();
        serde_json::to_string(&Msg::JoinRequest { id, proof: proof.into(), signature }).unwrap()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn forged_signature_is_rejected() {
        let e = env();
        let inv = new_invite(&e).await;
        let (ana, mallory) = (test_identity("Ana"), test_identity("Mal"));
        let mut ch = connect(&e, LinkKind::Lan);
        let (_, nonce, _) = raw_challenge(&mut ch).await;
        // Diz ser a Ana, mas assina com a chave de outra pessoa.
        let proof = invite_proof(&inv.t, &nonce);
        ch.tx.send(Frame::Text(join_msg(&ana, &nonce, &proof, &mallory))).unwrap();
        assert_eq!(error_code(&mut ch).await, "bad-signature");
        assert!(e.host.snapshot().pending.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn captured_request_cannot_be_replayed() {
        let e = env();
        let inv = new_invite(&e).await;
        let ana = test_identity("Ana");

        // Primeira conexão: a mensagem é válida para o nonce dela.
        let mut first = connect(&e, LinkKind::Lan);
        let (_, nonce1, _) = raw_challenge(&mut first).await;
        let captured = join_msg(&ana, &nonce1, &invite_proof(&inv.t, &nonce1), &ana);

        // Segunda conexão: o host usa outro nonce, então a cópia não vale.
        let mut second = connect(&e, LinkKind::Lan);
        let (_, nonce2, _) = raw_challenge(&mut second).await;
        assert_ne!(nonce1, nonce2);
        second.tx.send(Frame::Text(captured)).unwrap();
        assert_eq!(error_code(&mut second).await, "bad-signature");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn wrong_invite_token_is_refused_even_with_a_valid_signature() {
        let e = env();
        let _inv = new_invite(&e).await;
        let ana = test_identity("Ana");
        let mut ch = connect(&e, LinkKind::Lan);
        let (_, nonce, _) = raw_challenge(&mut ch).await;
        ch.tx.send(Frame::Text(join_msg(&ana, &nonce, &invite_proof(&new_nonce(), &nonce), &ana))).unwrap();
        assert_eq!(error_code(&mut ch).await, "bad-invite");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn garbage_and_oversized_messages_end_the_dialog() {
        let e = env();
        let mut ch = connect(&e, LinkKind::Lan);
        ch.tx.send(Frame::Text("isto não é json".into())).unwrap();
        assert_eq!(error_code(&mut ch).await, "bad-message");

        let mut ch = connect(&e, LinkKind::Lan);
        ch.tx.send(Frame::Text("x".repeat(MAX_CONTROL_LEN + 1))).unwrap();
        assert_eq!(error_code(&mut ch).await, "bad-message");

        // JoinRequest antes do Hello também é recusado.
        let mut ch = connect(&e, LinkKind::Lan);
        let ana = test_identity("Ana");
        ch.tx.send(Frame::Text(join_msg(&ana, &new_nonce(), "", &ana))).unwrap();
        assert_eq!(error_code(&mut ch).await, "bad-message");
        assert!(e.hub.snapshot().slots.iter().all(|s| s.device.is_none()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn client_refuses_a_host_that_is_not_the_one_in_the_invite() {
        let e = env();
        let inv = new_invite(&e).await;
        let ana = test_identity("Ana");
        let mut impostor_invite_host = inv.h.clone();
        impostor_invite_host.public_key = identity_of(&test_identity("Outro")).public_key;
        let (r, _) = handshake(&ana, connect(&e, LinkKind::Lan), &impostor_invite_host, Some(inv.t.clone())).await.unwrap();
        assert!(matches!(r, Err(HandshakeFail::Failed(m)) if m.contains("não é o do convite")));
        assert!(e.host.snapshot().pending.is_empty(), "o cliente nem chegou a enviar o pedido");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn duplicate_pending_and_abandoned_requests() {
        let e = env();
        let inv = new_invite(&e).await;
        let ana = test_identity("Ana");
        let t1 = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone()));
        let _ = pending_id(&e).await;

        // Mesmo convite, outra tentativa enquanto a primeira espera: ocupado.
        let (r, _) = handshake(&test_identity("Bia"), connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone())).await.unwrap();
        assert!(matches!(r, Err(HandshakeFail::Failed(m)) if m.contains("esperando")));
        assert_eq!(e.host.snapshot().pending.len(), 1);

        // O amigo desiste: o cartão some sozinho.
        t1.abort();
        let _ = t1.await;
        wait_for("cartão removido", || e.host.snapshot().pending.is_empty()).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn full_room_is_reported_to_the_friend() {
        let e = env();
        // Ocupa os 4 slots com celulares simulados.
        let token = e.hub.start_pairing();
        let mut _keep = Vec::new();
        for i in 0..4 {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            e.hub
                .join(
                    JoinRequest {
                        credential: Credential::Token(token.clone()),
                        client_id: format!("phone{i}"),
                        name: "x".into(),
                        mode: PadKind::Xinput,
                        link: LinkKind::Lan,
                    },
                    tx,
                )
                .unwrap();
            _keep.push(rx);
        }
        let inv = new_invite(&e).await;
        let ana = test_identity("Ana");
        let t = handshake(&ana, connect(&e, LinkKind::Lan), &inv.h, Some(inv.t.clone()));
        let id = pending_id(&e).await;
        e.host.decide(id, true, false).unwrap();
        let (r, _) = t.await.unwrap();
        assert!(matches!(r, Err(HandshakeFail::Failed(m)) if m.contains("slots")));
    }

    #[test]
    fn discovery_answers_only_for_active_invites_or_trusted_hosts() {
        let e = env();
        e.host.set_port(47801);
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let inv = rt.block_on(new_invite(&e));
        let me = identity_of(&e.host.identity);

        let by_hint = Probe { pta: 1, hint: Some(invite_hint(&inv.t)), host_key: None };
        let reply = e.host.answer(&by_hint).expect("convite ativo");
        assert_eq!((reply.key.as_str(), reply.port), (me.public_key.as_str(), 47801));
        assert!(e.host.answer(&Probe { pta: 1, hint: Some("0000000000000000".into()), host_key: None }).is_none());

        // Sem amigos confiáveis, procurar pela chave do host não revela nada.
        let by_key = Probe { pta: 1, hint: None, host_key: Some(me.public_key.clone()) };
        assert!(e.host.answer(&by_key).is_none());
        e.host.trust.trust(&identity_of(&test_identity("Ana"))).unwrap();
        assert!(e.host.answer(&by_key).is_some());

        // Convite cancelado deixa de responder.
        assert!(e.host.cancel_invite(&invite_hint(&inv.t)));
        assert!(e.host.answer(&by_hint).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn invite_limit_and_cancel() {
        let e = env();
        for _ in 0..MAX_INVITES {
            e.host.create_invite().await.unwrap();
        }
        assert!(e.host.create_invite().await.is_err());
        let hint = e.host.snapshot().invites[0].hint.clone();
        assert!(e.host.cancel_invite(&hint));
        assert!(!e.host.cancel_invite(&hint));
        assert!(e.host.create_invite().await.is_ok());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn offline_invite_has_no_internet_offer_and_answers_are_checked() {
        let e = env();
        let info = e.host.create_invite().await.unwrap();
        assert!(!info.internet, "sem candidato público, sem oferta");
        assert!(info.link.starts_with("pta1:"));
        // Código de resposta de um convite que não existe, ou lixo.
        let stray = invite::encode_answer("0000000000000000", "v=0");
        assert!(e.host.submit_answer(&stray).await.is_err());
        assert!(e.host.submit_answer("lixo").await.is_err());
        // Convite sem oferta não aceita resposta.
        let own = invite::encode_answer(&info.hint, "v=0");
        assert!(e.host.submit_answer(&own).await.unwrap_err().contains("Internet"));
    }
}
