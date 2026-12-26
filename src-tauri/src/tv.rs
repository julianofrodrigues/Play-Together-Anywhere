//! (v0.6.0) TV na mesma rede: a página `http://<ip-do-PC>:47800/tv` no navegador da TV.
//!
//! Sem Miracast e sem app na TV. A página detecta o que o navegador suporta e escolhe a rota:
//! WebRTC (H.264 + Opus, o menor atraso, como os amigos) ou MSE (fMP4 pelo WebSocket, para
//! navegadores antigos; `stream/mse.rs`). Se o WebRTC conectar mas não mostrar imagem, ela troca
//! para MSE sozinha.
//!
//! **Segurança** (a página é pública na rede local; a transmissão não):
//! - O WebSocket `/tv/ws` só aceita endereços da rede local (ou do próprio PC) e a mesma origem.
//! - Cada pedido mostra um **código de 4 dígitos** na TV e no PC. Só depois de **Aceitar** no PC a
//!   TV vira um destino da transmissão. Pedidos pendentes: no máximo `MAX_PENDING` (um por
//!   endereço), e cada um expira em `PENDING_TTL`.
//! - A TV aprovada só assiste: não transmite, não manda manete nem mouse (`StreamService`).
//! - Retomada: a TV aprovada recebe um token aleatório de 256 bits (guardado só na sessão do
//!   navegador dela). Se a conexão cair, o token vale por `RESUME_TTL` para voltar sem novo
//!   pedido. Desconectar a TV pelo PC apaga o token. O PC guarda só o SHA-256 do token.
//! - Na rota MSE a imagem vai sem criptografia na rede local (como a página do controle). Na
//!   rota WebRTC vai criptografada (DTLS-SRTP).

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message as AxMsg, WebSocket};
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{oneshot, Notify};

use crate::auth::PeerId;
use crate::stream::mse::TvOut;
use crate::stream::{StreamService, TvLink, TvRoute};
use crate::transport::Frame;

/// Evento com o `TvSnapshot` (pedidos e TVs conectadas).
pub const TV_EVENT: &str = "tv-changed";
pub const MAX_PENDING: usize = 3;
/// TVs aprovadas ao mesmo tempo (cada uma conta como um amigo na transmissão).
pub const MAX_TVS: usize = 4;
pub const PENDING_TTL: Duration = Duration::from_secs(120);
pub const RESUME_TTL: Duration = Duration::from_secs(600);
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Maior mensagem aceita da TV (a resposta SDP do WebRTC cabe com folga).
pub const MAX_TV_MESSAGE: usize = 80 * 1024;
pub const MAX_NAME: usize = 24;
/// Mensagens aceitas de uma TV aprovada a cada segundo (respostas, sair, voltar, rota).
pub const MAX_TV_MESSAGES_PER_SECOND: u32 = 10;
/// Mensagens que uma TV ainda não aprovada pode mandar enquanto espera (ela não precisa de nenhuma).
pub const MAX_PENDING_MESSAGES: u32 = 20;

/// Janela de 1 s com no máximo `MAX_TV_MESSAGES_PER_SECOND` mensagens.
struct RateLimit {
    window: Instant,
    count: u32,
}

impl RateLimit {
    fn new(now: Instant) -> Self {
        Self { window: now, count: 0 }
    }

    fn allow(&mut self, now: Instant) -> bool {
        if now.duration_since(self.window) >= Duration::from_secs(1) {
            self.window = now;
            self.count = 0;
        }
        self.count += 1;
        self.count <= MAX_TV_MESSAGES_PER_SECOND
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PendingTv {
    pub id: u64,
    pub name: String,
    pub code: String,
    pub address: String,
    pub route: TvRoute,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedTv {
    pub id: u64,
    pub name: String,
    pub address: String,
    pub route: TvRoute,
    /// Id do par na transmissão (`StreamSnapshot.links`).
    pub link_id: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TvSnapshot {
    pub pending: Vec<PendingTv>,
    pub tvs: Vec<ConnectedTv>,
}

/// Primeira mensagem da página.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Hello {
    Hello {
        #[serde(default)]
        name: String,
        route: TvRoute,
        #[serde(default)]
        resume: Option<String>,
    },
}

/// Mensagens da TV depois de aprovada que não são da transmissão.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum TvMsg {
    Route { route: TvRoute },
    Ping,
}

struct Pending {
    name: String,
    code: String,
    ip: IpAddr,
    route: TvRoute,
    decide: Option<oneshot::Sender<bool>>,
}

struct Connected {
    name: String,
    ip: IpAddr,
    route: TvRoute,
    link_id: u64,
    resume_key: String,
    kick: Arc<Notify>,
}

struct Resume {
    token_hash: [u8; 32],
    /// Chave estável da TV na transmissão (a mesma em cada retomada: o convite volta sozinho).
    key: String,
    name: String,
    code: String,
    /// `None` enquanto a TV está conectada.
    until: Option<Instant>,
}

#[derive(Default)]
struct TvState {
    pending: BTreeMap<u64, Pending>,
    connected: BTreeMap<u64, Connected>,
    resumes: Vec<Resume>,
}

type Listener = Box<dyn Fn(TvSnapshot) + Send + Sync>;

pub struct TvService {
    stream: Arc<StreamService>,
    state: Mutex<TvState>,
    listener: Mutex<Option<Listener>>,
    next_id: AtomicU64,
}

/// Nome mostrado no PC: sem caracteres de controle nem `#` (o `#` separa o código), no máximo
/// `MAX_NAME` caracteres.
pub fn clean_name(raw: &str) -> String {
    let s: String = raw.chars().filter(|c| !c.is_control() && *c != '#').take(MAX_NAME).collect();
    let s = s.trim();
    if s.is_empty() {
        "TV".into()
    } else {
        s.to_owned()
    }
}

fn hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Comparação sem atalho (o tempo não revela quantos bytes batem).
fn same(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn json(v: serde_json::Value) -> Frame {
    Frame::Text(v.to_string())
}

impl TvService {
    pub fn new(stream: Arc<StreamService>) -> Arc<Self> {
        Arc::new(Self { stream, state: Mutex::new(TvState::default()), listener: Mutex::new(None), next_id: AtomicU64::new(1) })
    }

    pub fn set_listener(&self, f: impl Fn(TvSnapshot) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
    }

    fn lock(&self) -> MutexGuard<'_, TvState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn snapshot(&self) -> TvSnapshot {
        let st = self.lock();
        TvSnapshot {
            pending: st
                .pending
                .iter()
                .map(|(&id, p)| PendingTv { id, name: p.name.clone(), code: p.code.clone(), address: p.ip.to_string(), route: p.route })
                .collect(),
            tvs: st
                .connected
                .iter()
                .map(|(&id, c)| ConnectedTv { id, name: c.name.clone(), address: c.ip.to_string(), route: c.route, link_id: c.link_id })
                .collect(),
        }
    }

    fn publish(&self) {
        let snap = self.snapshot();
        if let Some(l) = self.listener.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            l(snap);
        }
    }

    /// O dono do PC aceitou ou recusou um pedido.
    pub fn decide(&self, id: u64, accept: bool) -> Result<(), String> {
        let tx = {
            let mut st = self.lock();
            if !st.pending.contains_key(&id) {
                return Err("Este pedido já expirou.".into());
            }
            if accept && st.connected.len() >= MAX_TVS {
                return Err(format!("Dá para ter no máximo {MAX_TVS} TVs conectadas."));
            }
            st.pending.get_mut(&id).and_then(|p| p.decide.take())
        };
        if let Some(tx) = tx {
            let _ = tx.send(accept);
        }
        Ok(())
    }

    /// Desconecta uma TV e apaga a retomada dela (precisa de novo pedido para voltar).
    pub fn disconnect(&self, id: u64) -> bool {
        let found = {
            let mut st = self.lock();
            match st.connected.get(&id) {
                Some(c) => {
                    let key = c.resume_key.clone();
                    c.kick.notify_one();
                    st.resumes.retain(|r| r.key != key);
                    true
                }
                None => false,
            }
        };
        found
    }

    /// Pedido novo. Devolve o id e o código, ou o motivo da recusa.
    fn add_pending(&self, name: String, ip: IpAddr, route: TvRoute) -> Result<(u64, String, oneshot::Receiver<bool>), &'static str> {
        let mut st = self.lock();
        if st.pending.len() >= MAX_PENDING {
            return Err("Há pedidos demais esperando no PC. Tente de novo em alguns minutos.");
        }
        if st.pending.values().any(|p| p.ip == ip) {
            return Err("Esta TV já tem um pedido esperando no PC.");
        }
        let code = format!("{:04}", rand::thread_rng().gen_range(0..10_000));
        let (tx, rx) = oneshot::channel();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        st.pending.insert(id, Pending { name, code: code.clone(), ip, route, decide: Some(tx) });
        Ok((id, code, rx))
    }

    fn remove_pending(&self, id: u64) {
        self.lock().pending.remove(&id);
        self.publish();
    }

    /// Retomada válida: devolve (chave, nome, código) e marca a retomada como em uso.
    fn take_resume(&self, token: &str) -> Option<(String, String, String)> {
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let h = hash(token);
        let now = Instant::now();
        let mut st = self.lock();
        st.resumes.retain(|r| r.until.map_or(true, |u| u > now));
        if st.connected.len() >= MAX_TVS {
            return None;
        }
        let r = st.resumes.iter_mut().find(|r| r.until.is_some() && same(&r.token_hash, &h))?;
        r.until = None;
        Some((r.key.clone(), r.name.clone(), r.code.clone()))
    }

    /// Token novo para uma TV aprovada (o anterior deixa de valer).
    fn issue_resume(&self, key: &str, name: &str, code: &str) -> String {
        let token = hex::encode(rand::random::<[u8; 32]>());
        let mut st = self.lock();
        st.resumes.retain(|r| r.key != key);
        st.resumes.push(Resume { token_hash: hash(&token), key: key.into(), name: name.into(), code: code.into(), until: None });
        token
    }

    /// Atende o WebSocket de uma TV (`/tv/ws`). `ip` já foi conferido como da rede local.
    pub async fn session(self: Arc<Self>, socket: WebSocket, ip: IpAddr) {
        let (mut sink, mut stream) = socket.split();
        // 1. Apresentação.
        let hello = match tokio::time::timeout(HELLO_TIMEOUT, stream.next()).await {
            Ok(Some(Ok(AxMsg::Text(t)))) => serde_json::from_str::<Hello>(&t).ok(),
            _ => None,
        };
        let Some(Hello::Hello { name, route, resume }) = hello else {
            let _ = sink.send(AxMsg::Close(None)).await;
            return;
        };
        let name = clean_name(&name);

        // 2. Retomada, ou pedido com código e espera pela decisão no PC.
        let (key, name, code) = match resume.as_deref().and_then(|t| self.take_resume(t)) {
            Some(r) => r,
            None => {
                let (id, code, mut rx) = match self.add_pending(name.clone(), ip, route) {
                    Ok(p) => p,
                    Err(reason) => {
                        let _ = sink.send(AxMsg::Text(serde_json::json!({ "type": "rejected", "reason": reason }).to_string())).await;
                        let _ = sink.send(AxMsg::Close(None)).await;
                        return;
                    }
                };
                self.publish();
                if sink.send(AxMsg::Text(serde_json::json!({ "type": "code", "code": code }).to_string())).await.is_err() {
                    return self.remove_pending(id);
                }
                let deadline = tokio::time::sleep(PENDING_TTL);
                tokio::pin!(deadline);
                // Enquanto espera, a TV não tem nada a dizer: mensagens demais fecham a conexão.
                let mut chatter = 0u32;
                let accepted = loop {
                    tokio::select! {
                        d = &mut rx => break d.unwrap_or(false),
                        _ = &mut deadline => break false,
                        m = stream.next() => match m {
                            // A TV fechou a página: o pedido some do PC.
                            None | Some(Err(_)) | Some(Ok(AxMsg::Close(_))) => return self.remove_pending(id),
                            _ => {
                                chatter += 1;
                                if chatter > MAX_PENDING_MESSAGES {
                                    let _ = sink.send(AxMsg::Close(None)).await;
                                    return self.remove_pending(id);
                                }
                            }
                        },
                    }
                };
                self.remove_pending(id);
                if !accepted {
                    let _ = sink
                        .send(AxMsg::Text(serde_json::json!({ "type": "rejected", "reason": "O PC recusou ou não respondeu a tempo." }).to_string()))
                        .await;
                    let _ = sink.send(AxMsg::Close(None)).await;
                    return;
                }
                (format!("tv-{}", hex::encode(rand::random::<[u8; 24]>())), name, code)
            }
        };
        let token = self.issue_resume(&key, &name, &code);
        if sink.send(AxMsg::Text(serde_json::json!({ "type": "approved", "resume": token, "name": name }).to_string())).await.is_err() {
            return self.release(&key, None, false);
        }

        // 3. Aprovada: vira um par da transmissão.
        let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<Frame>();
        let queued = Arc::new(AtomicUsize::new(0));
        let writer_queued = queued.clone();
        let writer = tokio::spawn(async move {
            while let Some(f) = out_rx.recv().await {
                let (m, n) = match f {
                    Frame::Text(t) => (AxMsg::Text(t), 0),
                    Frame::Binary(b) => {
                        let n = b.len();
                        (AxMsg::Binary(b), n)
                    }
                };
                let r = sink.send(m).await;
                if n > 0 {
                    writer_queued.fetch_sub(n.min(writer_queued.load(Ordering::Relaxed)), Ordering::Relaxed);
                }
                if r.is_err() {
                    break;
                }
            }
            let _ = sink.send(AxMsg::Close(None)).await;
        });
        let peer = PeerId { nick: name.clone(), tag: code.clone(), public_key: key.clone() };
        let out = TvOut { tx: out_tx.clone(), queued };
        let guard = self.stream.register_tv(peer, TvLink { out, route });
        let link_id = guard.id;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let kick = Arc::new(Notify::new());
        self.lock().connected.insert(id, Connected { name, ip, route, link_id, resume_key: key.clone(), kick: kick.clone() });
        self.publish();

        let mut kicked = false;
        let mut limiter = RateLimit::new(Instant::now());
        loop {
            tokio::select! {
                _ = kick.notified() => {
                    kicked = true;
                    let _ = out_tx.send(json(serde_json::json!({ "type": "kicked" })));
                    break;
                }
                m = stream.next() => match m {
                    // Mensagens acima do limite são descartadas (cada "streamJoin" cria uma conexão nova).
                    Some(Ok(AxMsg::Text(t))) => {
                        if limiter.allow(Instant::now()) {
                            self.on_text(id, link_id, &t);
                        }
                    }
                    Some(Ok(AxMsg::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
            }
        }
        drop(guard);
        drop(out_tx);
        // Deixa o "kicked" sair antes de fechar.
        let _ = tokio::time::timeout(Duration::from_millis(500), writer).await;
        self.release(&key, Some(id), kicked);
    }

    fn on_text(&self, id: u64, link_id: u64, text: &str) {
        if self.stream.on_text(link_id, text) {
            return;
        }
        match serde_json::from_str::<TvMsg>(text) {
            Ok(TvMsg::Route { route }) => {
                if let Some(c) = self.lock().connected.get_mut(&id) {
                    c.route = route;
                }
                self.stream.set_tv_route(link_id, route);
                self.publish();
            }
            Ok(TvMsg::Ping) | Err(_) => {}
        }
    }

    /// A sessão terminou: a retomada passa a contar o prazo (ou é apagada, se o PC desconectou).
    fn release(&self, key: &str, id: Option<u64>, kicked: bool) {
        {
            let mut st = self.lock();
            if let Some(id) = id {
                st.connected.remove(&id);
            }
            if kicked {
                st.resumes.retain(|r| r.key != key);
            } else if let Some(r) = st.resumes.iter_mut().find(|r| r.key == key) {
                r.until = Some(Instant::now() + RESUME_TTL);
            }
        }
        self.publish();
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TvInfo {
    /// Endereços para digitar no navegador da TV (um por rede do PC).
    pub urls: Vec<String>,
    pub snapshot: TvSnapshot,
}

#[tauri::command]
pub fn tv_info(tv: tauri::State<'_, Arc<TvService>>, server: tauri::State<'_, crate::server::LocalServer>) -> TvInfo {
    let urls = match server.port() {
        Some(port) => crate::server::lan_hosts().into_iter().map(|h| format!("http://{h}:{port}/tv")).collect(),
        None => Vec::new(),
    };
    TvInfo { urls, snapshot: tv.snapshot() }
}

#[tauri::command]
pub fn tv_decide(tv: tauri::State<'_, Arc<TvService>>, id: u64, accept: bool) -> Result<(), String> {
    tv.decide(id, accept)
}

#[tauri::command]
pub fn tv_disconnect(tv: tauri::State<'_, Arc<TvService>>, id: u64) -> bool {
    tv.disconnect(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::Hub;
    use crate::gamepad::MockBackend;
    use std::net::Ipv4Addr;

    fn service() -> Arc<TvService> {
        let stream = StreamService::new(Arc::new(Hub::new(Arc::new(MockBackend::default()))), None);
        TvService::new(stream)
    }

    #[test]
    fn an_approved_tv_cannot_flood_the_pc() {
        let t0 = Instant::now();
        let mut r = RateLimit::new(t0);
        let passed = (0..100).filter(|_| r.allow(t0)).count() as u32;
        assert_eq!(passed, MAX_TV_MESSAGES_PER_SECOND);
        assert!(r.allow(t0 + Duration::from_secs(1)), "a janela seguinte volta a aceitar");
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  TV LG  "), "TV LG");
        assert_eq!(clean_name("Sala#1234\u{7}\n"), "Sala1234");
        assert_eq!(clean_name(""), "TV");
        assert_eq!(clean_name(&"x".repeat(100)).chars().count(), MAX_NAME);
    }

    #[test]
    fn pending_requests_are_limited_globally_and_per_address() {
        let svc = service();
        let ip = |n| IpAddr::V4(Ipv4Addr::new(192, 168, 0, n));
        let (a, code, _rx) = svc.add_pending("TV".into(), ip(10), TvRoute::Webrtc).unwrap();
        assert_eq!(code.len(), 4);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
        assert!(svc.add_pending("TV".into(), ip(10), TvRoute::Webrtc).is_err(), "um pedido por endereço");
        let _b = svc.add_pending("TV".into(), ip(11), TvRoute::Mse).unwrap();
        let _c = svc.add_pending("TV".into(), ip(12), TvRoute::Mse).unwrap();
        assert!(svc.add_pending("TV".into(), ip(13), TvRoute::Mse).is_err(), "no máximo {MAX_PENDING}");
        assert_eq!(svc.snapshot().pending.len(), MAX_PENDING);
        svc.remove_pending(a);
        assert!(svc.add_pending("TV".into(), ip(13), TvRoute::Mse).is_ok());
    }

    #[test]
    fn deciding_delivers_the_answer_once() {
        let svc = service();
        let (id, _, mut rx) = svc.add_pending("TV".into(), IpAddr::V4(Ipv4Addr::LOCALHOST), TvRoute::Webrtc).unwrap();
        svc.decide(id, true).unwrap();
        assert_eq!(rx.try_recv(), Ok(true));
        // Decidir de novo não faz nada; um pedido que não existe dá erro.
        svc.decide(id, false).unwrap();
        assert!(svc.decide(999, true).is_err());
    }

    #[test]
    fn resume_tokens_are_single_use_expire_and_are_checked_strictly() {
        let svc = service();
        let token = svc.issue_resume("tv-k", "TV LG", "4821");
        assert_eq!(token.len(), 64);
        // Conectada (sem prazo correndo): não dá para usar em outra sessão ao mesmo tempo.
        assert!(svc.take_resume(&token).is_none());
        svc.release("tv-k", None, false);
        assert!(svc.take_resume("zz").is_none(), "formato errado");
        assert!(svc.take_resume(&"0".repeat(64)).is_none(), "token errado");
        assert_eq!(svc.take_resume(&token), Some(("tv-k".into(), "TV LG".into(), "4821".into())));
        assert!(svc.take_resume(&token).is_none(), "em uso de novo");
        // Desconectada pelo PC: a retomada some.
        svc.release("tv-k", None, true);
        assert!(svc.take_resume(&token).is_none());
        // Prazo vencido.
        let t2 = svc.issue_resume("tv-2", "TV", "0001");
        svc.lock().resumes.iter_mut().for_each(|r| r.until = Some(Instant::now() - Duration::from_secs(1)));
        assert!(svc.take_resume(&t2).is_none());
    }

    /// Ponta a ponta com o servidor de verdade: pedido, código, aprovação no PC, a TV na lista da
    /// transmissão, retomada sem novo pedido e as recusas (outra origem, página com CSP).
    #[test]
    fn a_tv_asks_is_approved_and_resumes_over_the_real_server() {
        use crate::identity::test_identity;
        use crate::peers::PeerService;
        use crate::server::LocalServer;
        use crate::trust::TrustStore;
        use futures_util::{SinkExt, StreamExt};
        use std::io::{Read, Write};
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        use tokio_tungstenite::tungstenite::Message as WsMsg;

        let hub = Arc::new(Hub::new(Arc::new(MockBackend::default())));
        let stream = StreamService::new(hub.clone(), None);
        let tv = TvService::new(stream.clone());
        let peers = PeerService::new(test_identity("Host"), hub.clone(), Arc::new(TrustStore::in_memory()), None);
        let server = LocalServer::start_with_tv(hub, peers, Some(tv.clone()));
        let port = server.port().unwrap();

        // A página tem CSP sem script inline e com blob: só para o vídeo.
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET /tv HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").unwrap();
        let mut page = String::new();
        s.read_to_string(&mut page).unwrap();
        let lower = page.to_ascii_lowercase();
        assert!(lower.starts_with("http/1.1 200"), "{page}");
        assert!(lower.contains("script-src 'self'") && lower.contains("media-src 'self' blob:") && !lower.contains("unsafe"));

        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(async {
            let open = |origin: &str| {
                let mut req = format!("ws://127.0.0.1:{port}/tv/ws").into_client_request().unwrap();
                req.headers_mut().insert("Origin", origin.parse().unwrap());
                tokio_tungstenite::connect_async(req)
            };
            async fn next_json<S>(ws: &mut S) -> serde_json::Value
            where
                S: futures_util::Stream<Item = Result<WsMsg, tokio_tungstenite::tungstenite::Error>> + Unpin,
            {
                loop {
                    match tokio::time::timeout(Duration::from_secs(5), ws.next()).await.expect("mensagem a tempo") {
                        Some(Ok(WsMsg::Text(t))) => return serde_json::from_str(&t).unwrap(),
                        Some(Ok(_)) => continue,
                        other => panic!("conexão fechou: {other:?}"),
                    }
                }
            }

            // Outra origem: recusada antes de abrir.
            assert!(open("http://evil.example").await.is_err());

            let same = format!("http://127.0.0.1:{port}");
            let (mut ws, _) = open(&same).await.expect("a TV conecta");
            ws.send(WsMsg::Text(r#"{"type":"hello","name":"TV\u0007 LG#1","route":"webrtc"}"#.into())).await.unwrap();
            let code = next_json(&mut ws).await;
            assert_eq!(code["type"], "code");
            let code = code["code"].as_str().unwrap().to_owned();
            let pending = tv.snapshot().pending;
            assert_eq!(pending.len(), 1);
            assert_eq!((pending[0].name.as_str(), pending[0].code.as_str()), ("TV LG1", code.as_str()));
            assert!(stream.snapshot().links.is_empty(), "antes de aceitar, a TV não é destino");

            tv.decide(pending[0].id, true).unwrap();
            let ok = next_json(&mut ws).await;
            assert_eq!(ok["type"], "approved");
            let token = ok["resume"].as_str().unwrap().to_owned();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            while stream.snapshot().links.is_empty() {
                assert!(tokio::time::Instant::now() < deadline, "a TV não entrou na lista");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let link = &stream.snapshot().links[0];
            assert_eq!((link.peer.clone(), link.tv), (format!("TV LG1#{code}"), Some(TvRoute::Webrtc)));
            assert_eq!(tv.snapshot().tvs.len(), 1);

            // A TV cai: sai da lista, e volta com o token sem pedir de novo.
            drop(ws);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            while !stream.snapshot().links.is_empty() || !tv.snapshot().tvs.is_empty() {
                assert!(tokio::time::Instant::now() < deadline, "a TV não saiu");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let (mut ws, _) = open(&same).await.unwrap();
            ws.send(WsMsg::Text(format!(r#"{{"type":"hello","name":"TV","route":"mse","resume":"{token}"}}"#).into())).await.unwrap();
            let again = next_json(&mut ws).await;
            assert_eq!(again["type"], "approved", "retomada sem código: {again}");
            assert!(tv.snapshot().pending.is_empty());

            // O PC desconecta a TV: ela é avisada e o token deixa de valer.
            let id = loop {
                if let Some(t) = tv.snapshot().tvs.first() {
                    break t.id;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            assert_eq!(tv.snapshot().tvs[0].route, TvRoute::Mse);
            assert!(tv.disconnect(id));
            assert_eq!(next_json(&mut ws).await["type"], "kicked");
            let (mut ws, _) = open(&same).await.unwrap();
            ws.send(WsMsg::Text(format!(r#"{{"type":"hello","route":"webrtc","resume":"{token}"}}"#).into())).await.unwrap();
            assert_eq!(next_json(&mut ws).await["type"], "code", "token apagado: precisa de novo pedido");
            let p = tv.snapshot().pending[0].id;
            tv.decide(p, false).unwrap();
            assert_eq!(next_json(&mut ws).await["type"], "rejected");

            // Sem "hello" válido: a conexão é fechada e nada aparece no PC.
            let (mut ws, _) = open(&same).await.unwrap();
            ws.send(WsMsg::Text(r#"{"type":"streamAnswer","sid":1,"sdp":"v=0"}"#.into())).await.unwrap();
            let end = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap();
            assert!(matches!(end, None | Some(Ok(WsMsg::Close(_))) | Some(Err(_))), "{end:?}");
            assert!(tv.snapshot().pending.is_empty());
        });
    }

    #[test]
    fn only_the_hash_of_the_token_is_kept() {
        let svc = service();
        let token = svc.issue_resume("tv-k", "TV", "1");
        let st = svc.lock();
        assert_eq!(st.resumes[0].token_hash, hash(&token));
        assert!(!st.resumes[0].token_hash.iter().map(|b| format!("{b:02x}")).collect::<String>().contains(&token));
    }
}
