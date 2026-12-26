//! Servidor da rede local (LAN).
//!
//! Escuta em todas as interfaces (`0.0.0.0`), na primeira porta livre entre
//! 47800 e 47809, e serve:
//! - `GET /`               página do controle para o celular
//! - `GET /controller.js`, `/gamepad-map.js`, `/controller.css` e `/tokens.css` (paleta do PC)
//! - `GET /health`         responde "ok"
//! - `GET /ws`             WebSocket do controle (pacotes de 16 bytes, ver `protocol.rs`)
//!
//! A página é pública, mas o WebSocket só aceita quem apresenta o token do
//! QR Code, o código de 6 dígitos ou uma chave de retomada (ver `controllers.rs`).
//! O servidor roda numa thread própria com um runtime Tokio de thread única.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener as StdListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State as AxState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use crate::controllers::{Credential, Hub, Joined, JoinRequest, LinkKind, ServerMsg};
use crate::discovery::is_local_or_private;
use crate::gamepad::PadKind;
use crate::peers::PeerService;
use crate::protocol::InputPacket;
use crate::transport::{from_axum, Channel, Frame};
use crate::tv::TvService;
use tokio::time::Instant;

const PORT_RANGE: std::ops::RangeInclusive<u16> = 47800..=47809;
const PROBE_TIMEOUT: Duration = Duration::from_millis(300);
/// O celular manda um pacote ao menos a cada segundo; sem nada por este
/// tempo, a conexão é considerada morta e o slot é liberado.
const IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_WS_MESSAGE: usize = 1024;
/// O diálogo de convite (`/peer`) tem mensagens JSON maiores que um pacote de controle.
const MAX_PEER_WS_MESSAGE: usize = 8 * 1024;
const MAX_BAD_PACKETS: u32 = 50;
/// Pacotes de entrada aplicados por conexão a cada `PACKET_WINDOW`.
const MAX_PACKETS_PER_WINDOW: u32 = 120;
const PACKET_WINDOW: Duration = Duration::from_secs(1);

/// Paleta do app do PC. O celular usa o mesmo arquivo, então as cores dos
/// dois lados não têm como divergir.
const TOKENS_CSS: &str = include_str!("../../src/styles/tokens.css");
const INDEX_HTML: &str = include_str!("../controller/index.html");
const CONTROLLER_JS: &str = include_str!("../controller/controller.js");
const CONTROLLER_CSS: &str = include_str!("../controller/controller.css");
const GAMEPAD_MAP_JS: &str = include_str!("../controller/gamepad-map.js");

pub struct LocalServer {
    port: Option<u16>,
    start_error: Option<String>,
    hub: Arc<Hub>,
}

#[derive(Clone)]
struct AppState {
    hub: Arc<Hub>,
    peers: Arc<PeerService>,
    /// (v0.6.0) Pedidos e sessões das TVs (`/tv/ws`). `None` nos testes antigos.
    tv: Option<Arc<TvService>>,
}

/// (v0.6.0) Página da TV (`/tv`): ES5, sem dependências, para navegadores de TV antigos também.
const TV_HTML: &str = include_str!("../tv/index.html");
const TV_JS: &str = include_str!("../tv/tv.js");
const TV_CSS: &str = include_str!("../tv/tv.css");

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    running: bool,
    address: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingInfo {
    url: String,
    qr_svg: String,
    pin: String,
    expires_at: u64,
    host: String,
    hosts: Vec<String>,
    port: u16,
}

fn bind() -> std::io::Result<StdListener> {
    let mut last_err = None;
    for port in PORT_RANGE {
        match StdListener::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Ok(l) => return Ok(l),
            Err(e) => last_err = Some(e),
        }
    }
    StdListener::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| last_err.unwrap_or(e))
}

/// Endereços IPv4 privados desta máquina; o da rota padrão vem primeiro.
pub fn lan_hosts() -> Vec<String> {
    let mut hosts = Vec::new();
    if let Ok(IpAddr::V4(ip)) = local_ip_address::local_ip() {
        hosts.push(ip.to_string());
    }
    if let Ok(list) = local_ip_address::list_afinet_netifas() {
        for (_, ip) in list {
            if let IpAddr::V4(v4) = ip {
                let s = v4.to_string();
                if v4.is_private() && !hosts.contains(&s) {
                    hosts.push(s);
                }
            }
        }
    }
    hosts
}

impl LocalServer {
    #[cfg(test)]
    pub fn start(hub: Arc<Hub>, peers: Arc<PeerService>) -> Self {
        Self::start_with_tv(hub, peers, None)
    }

    /// (v0.6.0) Com o serviço das TVs (`/tv`).
    pub fn start_with_tv(hub: Arc<Hub>, peers: Arc<PeerService>, tv: Option<Arc<TvService>>) -> Self {
        let listener = match bind().and_then(|l| l.set_nonblocking(true).map(|_| l)) {
            Ok(l) => l,
            Err(e) => return Self { port: None, start_error: Some(format!("Falha ao iniciar: {e}")), hub },
        };
        let port = listener.local_addr().map(|a| a.port()).ok();
        if let Some(p) = port {
            peers.set_port(p);
        }
        let app = router(AppState { hub: hub.clone(), peers, tv });
        thread::Builder::new()
            .name("lan-server".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => return eprintln!("servidor LAN: runtime: {e}"),
                };
                rt.block_on(async move {
                    match tokio::net::TcpListener::from_std(listener) {
                        Ok(l) => {
                            if let Err(e) = axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>()).await {
                                eprintln!("servidor LAN parou: {e}");
                            }
                        }
                        Err(e) => eprintln!("servidor LAN: {e}"),
                    }
                });
            })
            .expect("não foi possível criar a thread do servidor");
        Self { port, start_error: None, hub }
    }

    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// Confirma com uma conexão real que o servidor ainda aceita clientes.
    pub fn status(&self) -> ServerStatus {
        let running = self.port.is_some_and(|p| {
            TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, p)), PROBE_TIMEOUT).is_ok()
        });
        let host = lan_hosts().into_iter().next().unwrap_or_else(|| "127.0.0.1".into());
        ServerStatus {
            running,
            address: self.port.map(|p| format!("{host}:{p}")),
            error: self.start_error.clone(),
        }
    }

    pub fn start_pairing(&self, host: Option<String>) -> Result<PairingInfo, String> {
        let port = self.port.ok_or("O servidor local não está rodando.")?;
        let hosts = lan_hosts();
        if hosts.is_empty() {
            return Err("Nenhuma rede local encontrada. Conecte o PC ao Wi-Fi ou a um cabo de rede.".into());
        }
        // Só aceita um endereço que é realmente desta máquina.
        let host = host.filter(|h| hosts.contains(h)).unwrap_or_else(|| hosts[0].clone());
        let token = self.hub.start_pairing();
        let url = format!("http://{host}:{port}/?t={token}");
        let qr_svg = qrcode::QrCode::new(url.as_bytes())
            .map_err(|e| format!("Falha ao gerar QR Code: {e}"))?
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(256, 256)
            .quiet_zone(true)
            .build();
        let pairing = self.hub.snapshot().pairing.ok_or("Falha ao iniciar o pareamento.")?;
        Ok(PairingInfo { url, qr_svg, pin: pairing.pin, expires_at: pairing.expires_at, host, hosts, port })
    }
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/controller.js", get(|| async { asset(CONTROLLER_JS, "text/javascript; charset=utf-8") }))
        .route("/controller.css", get(|| async { asset(CONTROLLER_CSS, "text/css; charset=utf-8") }))
        .route("/tokens.css", get(|| async { asset(TOKENS_CSS, "text/css; charset=utf-8") }))
        .route("/gamepad-map.js", get(|| async { asset(GAMEPAD_MAP_JS, "text/javascript; charset=utf-8") }))
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws_upgrade))
        .route("/peer", get(peer_upgrade))
        // (v0.6.0) TV na mesma rede.
        .route("/tv", get(tv_page))
        .route("/tv/", get(tv_page))
        .route("/tv.js", get(|| async { asset(TV_JS, "text/javascript; charset=utf-8") }))
        .route("/tv.css", get(|| async { asset(TV_CSS, "text/css; charset=utf-8") }))
        .route("/tv/ws", get(tv_upgrade))
        .with_state(state)
}

/// (v0.6.0) Página da TV. O vídeo da rota MSE usa um endereço `blob:`, e o WebSocket volta
/// para este mesmo servidor.
async fn tv_page(headers: HeaderMap) -> Response {
    let ws = safe_host(&headers).map(|h| format!(" ws://{h}")).unwrap_or_default();
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; media-src 'self' blob:; \
         connect-src 'self'{ws}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let mut resp = asset(TV_HTML, "text/html; charset=utf-8");
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    resp
}

/// (v0.6.0) WebSocket da TV: só da rede local (ou deste PC) e da mesma origem.
async fn tv_upgrade(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    AxState(AppState { tv, .. }): AxState<AppState>,
) -> Response {
    let Some(tv) = tv else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !is_local_or_private(addr.ip()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = addr.ip();
    ws.max_message_size(crate::tv::MAX_TV_MESSAGE)
        .max_frame_size(crate::tv::MAX_TV_MESSAGE)
        .on_upgrade(move |socket| tv.session(socket, ip))
}

fn asset(body: &'static str, content_type: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

/// Valor do cabeçalho Host, só se tiver um formato seguro de endereço.
fn safe_host(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .filter(|h| !h.is_empty() && h.len() <= 64)
        .filter(|h| h.bytes().all(|b| b.is_ascii_alphanumeric() || b".:-[]".contains(&b)))
}

async fn index(headers: HeaderMap) -> Response {
    // 'self' cobre ws:// na maioria dos navegadores; o host explícito cobre os antigos.
    let ws = safe_host(&headers).map(|h| format!(" ws://{h}")).unwrap_or_default();
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
         connect-src 'self'{ws}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let mut resp = asset(INDEX_HTML, "text/html; charset=utf-8");
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    // O token está na URL: nunca enviar como Referer.
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    resp
}

#[derive(Deserialize)]
struct WsQuery {
    t: Option<String>,
    pin: Option<String>,
    resume: Option<String>,
    cid: String,
    name: Option<String>,
    /// "xinput" (padrão) ou "dinput".
    mode: Option<String>,
}

/// Recusa WebSockets abertos por outros sites (o navegador sempre envia Origin).
fn same_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|o| o.to_str().ok()) else {
        return true; // clientes que não são navegador
    };
    safe_host(headers).is_some_and(|host| origin == format!("http://{host}"))
}

async fn ws_upgrade(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    Query(q): Query<WsQuery>,
    AxState(AppState { hub, .. }): AxState<AppState>,
) -> Response {
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let credential = if let Some(r) = q.resume {
        Credential::Resume(r)
    } else if let Some(t) = q.t {
        Credential::Token(t)
    } else if let Some(p) = q.pin {
        Credential::Pin(p)
    } else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mode = match q.mode.as_deref() {
        None => PadKind::Xinput,
        Some(m) => match PadKind::from_query(m) {
            Some(k) => k,
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let req = JoinRequest { credential, client_id: q.cid, name: q.name.unwrap_or_default(), mode, link: LinkKind::Lan };
    ws.max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
        .on_upgrade(move |socket| session(socket, hub, req))
}

/// Conexão de um amigo com convite (app do amigo, não o navegador do celular).
/// Quem vem de um endereço público (porta aberta no roteador) não é "LAN Direta".
async fn peer_upgrade(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    AxState(AppState { peers, .. }): AxState<AppState>,
) -> Response {
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let link = if is_local_or_private(addr.ip()) { LinkKind::Lan } else { LinkKind::Internet };
    ws.max_message_size(MAX_PEER_WS_MESSAGE)
        .max_frame_size(MAX_PEER_WS_MESSAGE)
        .on_upgrade(move |socket| async move { peers.handle_connection(from_axum(socket), link).await })
}

/// Limite de pacotes aplicados por conexão (defesa contra flooding; o celular
/// já envia no máximo ~60 por segundo). Acima do limite numa janela, o pacote
/// mais recente fica guardado e é aplicado quando a janela vira. Assim o
/// último estado (por exemplo, "soltou o botão") nunca se perde.
struct PacketLimiter {
    window_start: Instant,
    count: u32,
    pending: Option<Vec<u8>>,
}

impl PacketLimiter {
    fn new(now: Instant) -> Self {
        Self { window_start: now, count: 0, pending: None }
    }

    fn roll(&mut self, now: Instant) {
        if now >= self.window_start + PACKET_WINDOW {
            self.window_start = now;
            self.count = 0;
        }
    }

    /// Devolve o pacote se ele pode ser aplicado agora; senão o guarda.
    fn offer(&mut self, now: Instant, bytes: Vec<u8>) -> Option<Vec<u8>> {
        self.roll(now);
        if self.count < MAX_PACKETS_PER_WINDOW {
            self.count += 1;
            // Um pacote novo torna o guardado obsoleto.
            self.pending = None;
            Some(bytes)
        } else {
            self.pending = Some(bytes);
            None
        }
    }

    /// Pacote guardado, se a janela já virou.
    fn take_due(&mut self, now: Instant) -> Option<Vec<u8>> {
        self.roll(now);
        if self.count < MAX_PACKETS_PER_WINDOW {
            let p = self.pending.take()?;
            self.count += 1;
            Some(p)
        } else {
            None
        }
    }

    /// Quando há pacote guardado, o instante em que ele poderá ser aplicado.
    fn deadline(&self) -> Option<Instant> {
        self.pending.as_ref().map(|_| self.window_start + PACKET_WINDOW)
    }
}

fn text(msg: &ServerMsg) -> Frame {
    Frame::Text(serde_json::to_string(msg).unwrap_or_default())
}

/// Controle de celular (`/ws`): entra no hub e atende a sessão.
async fn session(socket: WebSocket, hub: Arc<Hub>, req: JoinRequest) {
    let (tx, rx) = unbounded_channel();
    let ch = from_axum(socket);
    match hub.join(req, tx) {
        Ok(joined) => serve_joined(ch, &hub, joined, rx, &|_| {}).await,
        Err(e) => {
            let msg = ServerMsg::Error { code: e.code().into(), message: e.to_string() };
            let _ = ch.tx.send(text(&msg));
            // `ch` sai de escopo: a mensagem de erro segue e a conexão é fechada.
        }
    }
}

/// Atende um aparelho que já entrou no hub (celular ou amigo): envia o
/// `welcome`, repassa as mensagens do hub e aplica os pacotes de entrada até a
/// conexão cair. Vale para qualquer transporte (WebSocket ou WebRTC).
/// `on_text` recebe as mensagens de texto do aparelho (a transmissão de tela
/// entre amigos usa esse caminho; os celulares não mandam texto).
pub(crate) async fn serve_joined(
    mut ch: Channel,
    hub: &Arc<Hub>,
    joined: Joined,
    mut rx: UnboundedReceiver<ServerMsg>,
    on_text: &(dyn Fn(String) + Send + Sync),
) {
    let conn = joined.conn_id;
    let welcome = ServerMsg::Welcome {
        slot: joined.slot,
        resume: joined.resume,
        pad_error: joined.pad_error,
        mode: joined.mode,
        reason: joined.reason,
    };

    if ch.tx.send(text(&welcome)).is_ok() {
        let mut bad_packets = 0u32;
        let mut limiter = PacketLimiter::new(Instant::now());
        loop {
            let due = limiter.deadline();
            tokio::select! {
                out = rx.recv() => {
                    let Some(msg) = out else { break };
                    let kicked = matches!(msg, ServerMsg::Kicked { .. });
                    if ch.tx.send(text(&msg)).is_err() || kicked {
                        break;
                    }
                }
                // Janela virou com um pacote guardado: aplica o estado mais recente.
                _ = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                    if let Some(bytes) = limiter.take_due(Instant::now()) {
                        hub.apply_input(conn, &bytes);
                    }
                }
                incoming = tokio::time::timeout(IDLE_TIMEOUT, ch.rx.recv()) => match incoming {
                    Ok(Some(Frame::Binary(bytes))) => {
                        if InputPacket::decode(&bytes).is_err() {
                            bad_packets += 1;
                            if bad_packets > MAX_BAD_PACKETS {
                                break;
                            }
                        } else if let Some(bytes) = limiter.offer(Instant::now(), bytes) {
                            hub.apply_input(conn, &bytes);
                        }
                    }
                    // O axum responde pings sozinho; o resto do texto vai para `on_text`.
                    Ok(Some(Frame::Text(t))) => on_text(t),
                    // Fechou, deu erro ou ficou mudo.
                    _ => break,
                },
            }
        }
    }
    hub.leave(conn);
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn server_status(server: State<'_, LocalServer>) -> ServerStatus {
    server.status()
}

#[tauri::command]
pub fn pairing_start(server: State<'_, LocalServer>, host: Option<String>) -> Result<PairingInfo, String> {
    server.start_pairing(host)
}

#[tauri::command]
pub fn pairing_stop(hub: State<'_, Arc<Hub>>) {
    hub.stop_pairing();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::MockBackend;
    use crate::protocol::{buttons, InputPacket, PadState};
    use std::io::{Read, Write};
    use tokio_tungstenite::tungstenite::Message as TMsg;

    use crate::identity::test_identity;
    use crate::trust::TrustStore;
    use futures_util::{SinkExt, StreamExt};

    fn start() -> (LocalServer, Arc<Hub>, Arc<MockBackend>) {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let peers = PeerService::new(test_identity("Host"), hub.clone(), Arc::new(TrustStore::in_memory()), None);
        (LocalServer::start(hub.clone(), peers), hub, backend)
    }

    fn http_get(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn serves_controller_page_with_security_headers() {
        let (server, _, _) = start();
        assert!(server.status().running);
        let port = server.port().unwrap();
        assert!(http_get(port, "/health").ends_with("ok"));
        let page = http_get(port, "/").to_ascii_lowercase();
        assert!(page.starts_with("http/1.1 200"));
        assert!(page.contains("content-security-policy"));
        assert!(page.contains("referrer-policy: no-referrer"));
        assert!(http_get(port, "/controller.js").starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn websocket_end_to_end() {
        let (server, hub, backend) = start();
        let port = server.port().unwrap();
        let token = hub.start_pairing();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            // Token errado: recebe erro.
            let url = format!("ws://127.0.0.1:{port}/ws?t=errado&cid=phone1&name=Teste");
            let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            let msg = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(msg.contains("\"type\":\"error\""), "{msg}");

            // Token certo: recebe welcome com slot 1 e o pacote chega ao controle virtual.
            let url = format!("ws://127.0.0.1:{port}/ws?t={token}&cid=phone1&name=Teste");
            let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            let msg = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(msg.contains("\"type\":\"welcome\"") && msg.contains("\"slot\":1"), "{msg}");

            let packet = InputPacket {
                flags: 0,
                state: PadState { buttons: buttons::B | buttons::DPAD_UP, lt: 9, ry: -77, ..Default::default() },
                seq: 3,
            };
            ws.send(TMsg::Binary(packet.encode().to_vec().into())).await.unwrap();
            wait_state(&backend, 0, packet.state).await;
            assert_eq!(hub.snapshot().slots[0].device.as_ref().unwrap().name, "Teste");

            // PC desconecta: o celular recebe "kicked" e o slot fica livre.
            assert!(hub.disconnect("phone1"));
            let msg = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(msg.contains("\"type\":\"kicked\""), "{msg}");
            assert!(hub.snapshot().slots[0].device.is_none());
        });
    }

    /// Espera o estado chegar ao controle simulado `index` (a sessão roda em outra thread).
    async fn wait_state(backend: &MockBackend, index: usize, expected: PadState) {
        for _ in 0..100 {
            if backend.handles().get(index).map(|h| h.state()) == Some(expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("estado não chegou: {:?}", backend.handles().get(index).map(|h| h.state()));
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    #[test]
    fn websocket_dinput_mode_and_home_button() {
        let (server, hub, backend) = start();
        let port = server.port().unwrap();
        let token = hub.start_pairing();
        runtime().block_on(async {
            let url = format!("ws://127.0.0.1:{port}/ws?t={token}&cid=ps&mode=dinput");
            let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            let msg = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(msg.contains("\"type\":\"welcome\""), "{msg}");
            assert_eq!(backend.handles()[0].kind, PadKind::Dinput);

            let packet = InputPacket {
                flags: crate::protocol::FLAG_DINPUT,
                state: PadState { buttons: buttons::HOME | buttons::A, ..Default::default() },
                seq: 0,
            };
            ws.send(TMsg::Binary(packet.encode().to_vec().into())).await.unwrap();
            wait_state(&backend, 0, packet.state).await;
            assert_eq!(backend.handles().len(), 1, "sem troca de modo, sem novo controle");
        });
    }

    /// Faz o handshake de WebSocket à mão e devolve a linha de status.
    fn raw_upgrade(port: u16, query: &str, origin: Option<&str>) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let origin = origin.map(|o| format!("Origin: {o}\r\n")).unwrap_or_default();
        write!(
            s,
            "GET /ws?{query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}\
             Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        )
        .unwrap();
        let mut buf = [0u8; 64];
        let n = s.read(&mut buf).unwrap();
        String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or_default().to_owned()
    }

    #[test]
    fn rejects_foreign_origin() {
        let (server, _, _) = start();
        let port = server.port().unwrap();
        assert!(raw_upgrade(port, "t=x&cid=a", Some("http://evil.example")).starts_with("HTTP/1.1 403"));
        // Mesmo host, mas com outro esquema/porta, também é outro site.
        let other_port = format!("http://127.0.0.1:{}", port + 1);
        assert!(raw_upgrade(port, "t=x&cid=a", Some(&other_port)).starts_with("HTTP/1.1 403"));
        let same = format!("http://127.0.0.1:{port}");
        assert!(raw_upgrade(port, "t=x&cid=a", Some(&same)).starts_with("HTTP/1.1 101"));
    }

    #[test]
    fn rejects_missing_credential_and_invalid_mode() {
        let (server, hub, _) = start();
        let port = server.port().unwrap();
        let token = hub.start_pairing();
        assert!(raw_upgrade(port, "cid=a", None).starts_with("HTTP/1.1 401"));
        assert!(raw_upgrade(port, &format!("t={token}"), None).starts_with("HTTP/1.1 400"), "sem cid");
        assert!(raw_upgrade(port, &format!("t={token}&cid=a&mode=ps5"), None).starts_with("HTTP/1.1 400"));
        assert!(hub.snapshot().slots.iter().all(|s| s.device.is_none()));
    }

    #[test]
    fn oversized_and_garbage_messages_drop_the_connection() {
        let (server, hub, backend) = start();
        let port = server.port().unwrap();
        let token = hub.start_pairing();
        runtime().block_on(async {
            // Mensagem acima de 1 KB: conexão encerrada e slot liberado.
            let url = format!("ws://127.0.0.1:{port}/ws?t={token}&cid=big");
            let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            ws.next().await.unwrap().unwrap(); // welcome
            let _ = ws.send(TMsg::Binary(vec![1u8; 4096].into())).await;
            let closed = tokio::time::timeout(Duration::from_secs(2), async {
                while let Some(Ok(m)) = ws.next().await {
                    if m.is_close() {
                        break;
                    }
                }
            })
            .await;
            assert!(closed.is_ok(), "a conexão deveria fechar");

            // Muitos pacotes inválidos: conexão encerrada; nenhum chegou ao controle.
            let url = format!("ws://127.0.0.1:{port}/ws?t={token}&cid=junk");
            let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            ws.next().await.unwrap().unwrap();
            for _ in 0..=MAX_BAD_PACKETS {
                if ws.send(TMsg::Binary(vec![9u8; 16].into())).await.is_err() {
                    break;
                }
            }
            let closed = tokio::time::timeout(Duration::from_secs(2), async {
                while let Some(Ok(m)) = ws.next().await {
                    if m.is_close() {
                        break;
                    }
                }
            })
            .await;
            assert!(closed.is_ok(), "a conexão deveria fechar");
            assert!(backend.handles().iter().all(|h| h.state() == PadState::default()));
        });
        // As sessões encerradas liberam os slots.
        std::thread::sleep(Duration::from_millis(100));
        assert!(hub.snapshot().slots.iter().all(|s| s.device.is_none()));
    }

    #[test]
    fn serves_shared_palette_and_only_known_routes() {
        let (server, _, _) = start();
        let port = server.port().unwrap();
        let css = http_get(port, "/tokens.css");
        assert!(css.starts_with("HTTP/1.1 200"));
        assert!(css.to_ascii_lowercase().contains("content-type: text/css"));
        assert!(css.contains("light-xbox360") && css.contains("dark-redmagic"));
        let js = http_get(port, "/gamepad-map.js");
        assert!(js.starts_with("HTTP/1.1 200") && js.contains("PtaGamepad"));
        for path in ["/../Cargo.toml", "/%2e%2e/Cargo.toml", "/src/server.rs", "/ws/../tokens.css.bak"] {
            assert!(http_get(port, path).starts_with("HTTP/1.1 404"), "{path}");
        }
    }

    #[test]
    fn packet_limiter_caps_and_never_loses_the_last_state() {
        let t0 = Instant::now();
        let mut l = PacketLimiter::new(t0);
        for i in 0..MAX_PACKETS_PER_WINDOW {
            assert!(l.offer(t0, vec![i as u8]).is_some());
        }
        // Acima do limite: guarda só o mais recente.
        assert!(l.offer(t0, vec![1]).is_none());
        assert!(l.offer(t0, vec![2]).is_none());
        assert_eq!(l.deadline(), Some(t0 + PACKET_WINDOW));
        assert_eq!(l.take_due(t0 + PACKET_WINDOW / 2), None, "ainda na mesma janela");
        assert_eq!(l.take_due(t0 + PACKET_WINDOW), Some(vec![2]));
        assert_eq!(l.deadline(), None);
        // Um pacote novo na janela seguinte descarta o guardado.
        let t1 = t0 + PACKET_WINDOW * 3;
        let mut l = PacketLimiter::new(t0);
        for _ in 0..=MAX_PACKETS_PER_WINDOW {
            l.offer(t0, vec![0]);
        }
        assert_eq!(l.offer(t1, vec![9]), Some(vec![9]));
        assert_eq!(l.take_due(t1), None);
    }

    /// Segurança: um celular inundando o PC de pacotes não passa do limite, e o
    /// último estado enviado (aqui, tudo solto) ainda chega ao controle.
    #[test]
    fn websocket_flood_is_capped_and_keeps_final_state() {
        let (server, hub, backend) = start();
        let port = server.port().unwrap();
        let token = hub.start_pairing();
        runtime().block_on(async {
            let url = format!("ws://127.0.0.1:{port}/ws?t={token}&cid=flood");
            let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
            ws.next().await.unwrap().unwrap();
            let pressed = InputPacket { flags: 0, state: PadState { buttons: buttons::A, ..Default::default() }, seq: 0 };
            let released = InputPacket { flags: 0, state: PadState::default(), seq: 1 };
            let flood = 600u32;
            for i in 0..flood {
                let p = if i + 1 == flood { released } else { pressed };
                ws.send(TMsg::Binary(p.encode().to_vec().into())).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            let applied = backend.handles()[0].update_count();
            assert!(applied <= MAX_PACKETS_PER_WINDOW as usize, "aplicados {applied}");
            // Depois que a janela vira, o estado final (solto) é aplicado.
            wait_state(&backend, 0, PadState::default()).await;
            tokio::time::sleep(PACKET_WINDOW).await;
            assert_eq!(backend.handles()[0].state(), PadState::default());
            assert!(backend.handles()[0].update_count() <= MAX_PACKETS_PER_WINDOW as usize + 1);
        });
    }

    /// A página do celular não carrega nada de fora da rede local.
    #[test]
    fn controller_page_has_no_external_resources() {
        for (name, body) in [("html", INDEX_HTML), ("js", CONTROLLER_JS), ("gamepad-map", GAMEPAD_MAP_JS), ("css", CONTROLLER_CSS)] {
            assert!(!body.contains("https://") && !body.contains("http://"), "{name}");
        }
    }

    /// As constantes do controller.js precisam bater com as do Rust.
    #[test]
    fn controller_js_constants_match_protocol() {
        let expect = [
            ("DPAD_UP", buttons::DPAD_UP),
            ("DPAD_DOWN", buttons::DPAD_DOWN),
            ("DPAD_LEFT", buttons::DPAD_LEFT),
            ("DPAD_RIGHT", buttons::DPAD_RIGHT),
            ("START", buttons::START),
            ("SELECT", buttons::SELECT),
            ("LS", buttons::LS),
            ("RS", buttons::RS),
            ("LB", buttons::LB),
            ("RB", buttons::RB),
            ("HOME", buttons::HOME),
            ("A", buttons::A),
            ("B", buttons::B),
            ("X", buttons::X),
            ("Y", buttons::Y),
        ];
        for (name, value) in expect {
            let line = format!("    {name}: {value:#06x},");
            assert!(CONTROLLER_JS.contains(&line), "falta `{line}` no controller.js");
        }
        let flags = [
            format!("const PROTOCOL_VERSION = {};", crate::protocol::PROTOCOL_VERSION),
            format!("const FLAG_PHYSICAL = {:#04x};", crate::protocol::FLAG_PHYSICAL_GAMEPAD),
            format!("const FLAG_DINPUT = {:#04x};", crate::protocol::FLAG_DINPUT),
        ];
        for line in flags {
            assert!(CONTROLLER_JS.contains(&line), "falta `{line}` no controller.js");
        }
    }
}
