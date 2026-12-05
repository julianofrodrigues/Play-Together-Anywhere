//! Servidor da rede local (LAN).
//!
//! Escuta em todas as interfaces (`0.0.0.0`), na primeira porta livre entre
//! 47800 e 47809, e serve:
//! - `GET /`               página do controle para o celular
//! - `GET /controller.js`  e `/controller.css`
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

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State as AxState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::mpsc::unbounded_channel;

use crate::controllers::{Credential, Hub, JoinRequest, ServerMsg};

const PORT_RANGE: std::ops::RangeInclusive<u16> = 47800..=47809;
const PROBE_TIMEOUT: Duration = Duration::from_millis(300);
/// O celular manda um pacote ao menos a cada segundo; sem nada por este
/// tempo, a conexão é considerada morta e o slot é liberado.
const IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_WS_MESSAGE: usize = 1024;
const MAX_BAD_PACKETS: u32 = 50;

const INDEX_HTML: &str = include_str!("../controller/index.html");
const CONTROLLER_JS: &str = include_str!("../controller/controller.js");
const CONTROLLER_CSS: &str = include_str!("../controller/controller.css");

pub struct LocalServer {
    port: Option<u16>,
    start_error: Option<String>,
    hub: Arc<Hub>,
}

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
    pub fn start(hub: Arc<Hub>) -> Self {
        let listener = match bind().and_then(|l| l.set_nonblocking(true).map(|_| l)) {
            Ok(l) => l,
            Err(e) => return Self { port: None, start_error: Some(format!("Falha ao iniciar: {e}")), hub },
        };
        let port = listener.local_addr().map(|a| a.port()).ok();
        let app = router(hub.clone());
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
                            if let Err(e) = axum::serve(l, app).await {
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

    #[cfg(test)]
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

fn router(hub: Arc<Hub>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/controller.js", get(|| async { asset(CONTROLLER_JS, "text/javascript; charset=utf-8") }))
        .route("/controller.css", get(|| async { asset(CONTROLLER_CSS, "text/css; charset=utf-8") }))
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws_upgrade))
        .with_state(hub)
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
    AxState(hub): AxState<Arc<Hub>>,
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
    let req = JoinRequest { credential, client_id: q.cid, name: q.name.unwrap_or_default() };
    ws.max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
        .on_upgrade(move |socket| session(socket, hub, req))
}

fn text(msg: &ServerMsg) -> Message {
    Message::Text(serde_json::to_string(msg).unwrap_or_default())
}

async fn session(socket: WebSocket, hub: Arc<Hub>, req: JoinRequest) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = unbounded_channel();

    let joined = match hub.join(req, tx) {
        Ok(j) => j,
        Err(e) => {
            let msg = ServerMsg::Error { code: e.code().into(), message: e.to_string() };
            let _ = sink.send(text(&msg)).await;
            let _ = sink.send(Message::Close(None)).await;
            return;
        }
    };
    let conn = joined.conn_id;
    let welcome = ServerMsg::Welcome { slot: joined.slot, resume: joined.resume, pad_error: joined.pad_error };

    if sink.send(text(&welcome)).await.is_ok() {
        let mut bad_packets = 0u32;
        loop {
            tokio::select! {
                out = rx.recv() => {
                    let Some(msg) = out else { break };
                    let kicked = matches!(msg, ServerMsg::Kicked { .. });
                    if sink.send(text(&msg)).await.is_err() || kicked {
                        break;
                    }
                }
                incoming = tokio::time::timeout(IDLE_TIMEOUT, stream.next()) => match incoming {
                    Ok(Some(Ok(Message::Binary(bytes)))) => {
                        if !hub.apply_input(conn, &bytes) {
                            bad_packets += 1;
                            if bad_packets > MAX_BAD_PACKETS {
                                break;
                            }
                        }
                    }
                    // Texto, ping e pong: o axum responde pings sozinho.
                    Ok(Some(Ok(Message::Text(_) | Message::Ping(_) | Message::Pong(_)))) => {}
                    // Fechou, deu erro ou ficou mudo.
                    _ => break,
                },
            }
        }
    }
    hub.leave(conn);
    let _ = sink.send(Message::Close(None)).await;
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

    fn start() -> (LocalServer, Arc<Hub>, Arc<MockBackend>) {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        (LocalServer::start(hub.clone()), hub, backend)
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
            for _ in 0..50 {
                let got = backend.last_states.lock().unwrap().first().map(|s| *s.lock().unwrap());
                if got == Some(packet.state) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert_eq!(*backend.last_states.lock().unwrap()[0].lock().unwrap(), packet.state);
            assert_eq!(hub.snapshot().slots[0].device.as_ref().unwrap().name, "Teste");

            // PC desconecta: o celular recebe "kicked" e o slot fica livre.
            assert!(hub.disconnect("phone1"));
            let msg = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(msg.contains("\"type\":\"kicked\""), "{msg}");
            assert!(hub.snapshot().slots[0].device.is_none());
        });
    }

    #[test]
    fn rejects_foreign_origin() {
        let (server, _, _) = start();
        let port = server.port().unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            s,
            "GET /ws?t=x&cid=a HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.example\r\n\
             Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        )
        .unwrap();
        let mut buf = [0u8; 64];
        let n = s.read(&mut buf).unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).starts_with("HTTP/1.1 403"));
    }
}
