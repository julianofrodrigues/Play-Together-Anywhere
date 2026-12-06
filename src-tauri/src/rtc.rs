//! Conexão Internet P2P (WebRTC) entre dois aparelhos, v0.3.0.
//!
//! Usa servidores STUN públicos para descobrir o endereço de cada lado e, se
//! configurado em `network.json`, servidores TURN como último recurso (quando
//! o roteador impede a conexão direta). O tráfego fica entre os dois PCs e é
//! criptografado pelo próprio WebRTC (DTLS).
//!
//! Não há servidor de sinalização: o convite carrega a "oferta" do host e o
//! amigo devolve uma "resposta" (texto curto) que o dono do PC cola no app.
//! Ambas já levam todos os candidatos ICE (sem trickle).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use webrtc::api::APIBuilder;
use webrtc::data_channel::data_channel_init::RTCDataChannelInit;
use webrtc::data_channel::RTCDataChannel;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;

use crate::transport::{from_data_channel, Channel};

const GATHER_TIMEOUT: Duration = Duration::from_secs(6);
const DATA_CHANNEL_LABEL: &str = "pta";
const MAX_SERVERS: usize = 8;
const MAX_URL_LEN: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TurnServer {
    pub urls: Vec<String>,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub credential: String,
}

/// Conteúdo de `network.json` (pasta de dados do app). Tudo é opcional.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NetConfig {
    #[serde(default = "default_stun")]
    pub stun_servers: Vec<String>,
    #[serde(default)]
    pub turn_servers: Vec<TurnServer>,
}

fn default_stun() -> Vec<String> {
    vec![
        "stun:stun.l.google.com:19302".into(),
        "stun:stun1.l.google.com:19302".into(),
        "stun:stun.cloudflare.com:3478".into(),
    ]
}

impl Default for NetConfig {
    fn default() -> Self {
        Self { stun_servers: default_stun(), turn_servers: Vec::new() }
    }
}

fn url_ok(url: &str, schemes: &[&str]) -> bool {
    url.len() <= MAX_URL_LEN
        && schemes.iter().any(|s| url.starts_with(s))
        && url.bytes().all(|b| b.is_ascii_graphic())
}

impl NetConfig {
    /// Lê o arquivo; sem arquivo ou com erro, usa os padrões (só STUN público).
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<NetConfig>(&raw).ok())
            .unwrap_or_default()
            .sanitized()
    }

    /// Descarta entradas com formato inesperado (o arquivo é editado à mão).
    pub fn sanitized(mut self) -> Self {
        self.stun_servers.retain(|u| url_ok(u, &["stun:", "stuns:"]));
        self.stun_servers.truncate(MAX_SERVERS);
        self.turn_servers.retain_mut(|t| {
            t.urls.retain(|u| url_ok(u, &["turn:", "turns:"]));
            !t.urls.is_empty() && t.username.len() <= 256 && t.credential.len() <= 256
        });
        self.turn_servers.truncate(MAX_SERVERS);
        self
    }

    pub fn has_turn(&self) -> bool {
        !self.turn_servers.is_empty()
    }

    pub(crate) fn ice_servers(&self) -> Vec<RTCIceServer> {
        let mut v = Vec::new();
        if !self.stun_servers.is_empty() {
            v.push(RTCIceServer { urls: self.stun_servers.clone(), ..Default::default() });
        }
        for t in &self.turn_servers {
            v.push(RTCIceServer {
                urls: t.urls.clone(),
                username: t.username.clone(),
                credential: t.credential.clone(),
                ..Default::default()
            });
        }
        v
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RtcError {
    #[error("Falha na conexão pela Internet: {0}")]
    Webrtc(String),
    #[error("Código de conexão inválido.")]
    BadDescription,
}

impl From<webrtc::Error> for RtcError {
    fn from(e: webrtc::Error) -> Self {
        RtcError::Webrtc(e.to_string())
    }
}

async fn new_pc(cfg: &NetConfig) -> Result<Arc<RTCPeerConnection>, RtcError> {
    let api = APIBuilder::new().build();
    let config = RTCConfiguration { ice_servers: cfg.ice_servers(), ..Default::default() };
    Ok(Arc::new(api.new_peer_connection(config).await?))
}

/// Define a descrição local e espera os candidatos ICE (ou o limite de tempo).
async fn gather(pc: &RTCPeerConnection, desc: RTCSessionDescription) -> Result<String, RtcError> {
    let mut done = pc.gathering_complete_promise().await;
    pc.set_local_description(desc).await?;
    let _ = tokio::time::timeout(GATHER_TIMEOUT, done.recv()).await;
    pc.local_description().await.map(|d| d.sdp).ok_or(RtcError::BadDescription)
}

/// Lado do host: oferta pronta para ir no convite e canal que abre quando o amigo responde.
pub struct HostRtc {
    pc: Arc<RTCPeerConnection>,
    pub offer: String,
    /// Chega aqui quando o canal de dados abre.
    pub opened: Option<oneshot::Receiver<Channel>>,
}

impl HostRtc {
    pub async fn new(cfg: &NetConfig) -> Result<Self, RtcError> {
        let pc = new_pc(cfg).await?;
        // Canal confiável e ordenado: carrega o diálogo de autorização e os pacotes de entrada.
        let dc = pc
            .create_data_channel(DATA_CHANNEL_LABEL, Some(RTCDataChannelInit { ordered: Some(true), ..Default::default() }))
            .await?;
        let (tx, rx) = oneshot::channel();
        let tx = Arc::new(std::sync::Mutex::new(Some(tx)));
        let adapter = from_data_channel(dc.clone());
        let adapter = Arc::new(std::sync::Mutex::new(Some(adapter)));
        dc.on_open(Box::new(move || {
            let ch = adapter.lock().unwrap_or_else(|p| p.into_inner()).take();
            let tx = tx.lock().unwrap_or_else(|p| p.into_inner()).take();
            if let (Some(ch), Some(tx)) = (ch, tx) {
                let _ = tx.send(ch);
            }
            Box::pin(async {})
        }));
        let offer = pc.create_offer(None).await?;
        let sdp = gather(&pc, offer).await?;
        Ok(Self { pc, offer: sdp, opened: Some(rx) })
    }

    /// Aplica a resposta do amigo; a conexão se completa sozinha.
    pub async fn accept_answer(&self, sdp: &str) -> Result<(), RtcError> {
        let answer = RTCSessionDescription::answer(sdp.to_owned()).map_err(|_| RtcError::BadDescription)?;
        self.pc.set_remote_description(answer).await?;
        Ok(())
    }

    pub async fn close(&self) {
        let _ = self.pc.close().await;
    }
}

/// Lado do cliente: responde a uma oferta.
pub struct ClientRtc {
    pc: Arc<RTCPeerConnection>,
    pub answer: String,
    pub opened: oneshot::Receiver<Channel>,
}

impl ClientRtc {
    pub async fn answer(cfg: &NetConfig, offer_sdp: &str) -> Result<Self, RtcError> {
        let pc = new_pc(cfg).await?;
        let (tx, rx) = oneshot::channel();
        let tx = Arc::new(std::sync::Mutex::new(Some(tx)));
        pc.on_data_channel(Box::new(move |dc: Arc<RTCDataChannel>| {
            if dc.label() == DATA_CHANNEL_LABEL {
                let adapter = Arc::new(std::sync::Mutex::new(Some(from_data_channel(dc.clone()))));
                let tx = tx.clone();
                dc.on_open(Box::new(move || {
                    let ch = adapter.lock().unwrap_or_else(|p| p.into_inner()).take();
                    let tx = tx.lock().unwrap_or_else(|p| p.into_inner()).take();
                    if let (Some(ch), Some(tx)) = (ch, tx) {
                        let _ = tx.send(ch);
                    }
                    Box::pin(async {})
                }));
            }
            Box::pin(async {})
        }));
        let offer = RTCSessionDescription::offer(offer_sdp.to_owned()).map_err(|_| RtcError::BadDescription)?;
        pc.set_remote_description(offer).await?;
        let answer = pc.create_answer(None).await?;
        let sdp = gather(&pc, answer).await?;
        Ok(Self { pc, answer: sdp, opened: rx })
    }

    pub fn peer_connection(&self) -> Arc<RTCPeerConnection> {
        self.pc.clone()
    }

    #[cfg(test)]
    pub async fn close(&self) {
        let _ = self.pc.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Frame;

    #[test]
    fn config_defaults_and_sanitizing() {
        let d = NetConfig::default();
        assert!(d.stun_servers.iter().all(|u| u.starts_with("stun:")) && !d.has_turn());

        let raw = r#"{
            "stunServers": ["stun:ok.example:3478", "http://evil", "stun:" ],
            "turnServers": [
                {"urls": ["turn:t.example:3478", "ftp://x"], "username": "u", "credential": "p"},
                {"urls": ["stun:not-turn"], "username": "u", "credential": "p"}
            ]
        }"#;
        let cfg = serde_json::from_str::<NetConfig>(raw).unwrap().sanitized();
        assert_eq!(cfg.stun_servers, ["stun:ok.example:3478", "stun:"]);
        assert_eq!(cfg.turn_servers.len(), 1);
        assert_eq!(cfg.turn_servers[0].urls, ["turn:t.example:3478"]);
        assert!(cfg.has_turn());
        // Campos ausentes: STUN padrão, sem TURN.
        let min = serde_json::from_str::<NetConfig>("{}").unwrap();
        assert_eq!(min, NetConfig::default());
    }

    #[test]
    fn missing_or_broken_file_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join(format!("pta-net-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(NetConfig::load(&dir.join("nao-existe.json")), NetConfig::default());
        let bad = dir.join("ruim.json");
        std::fs::write(&bad, "{ x").unwrap();
        assert_eq!(NetConfig::load(&bad), NetConfig::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Dois pares WebRTC no mesmo PC, sem STUN: oferta, resposta e troca de mensagens.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn offer_answer_and_data_channel_roundtrip() {
        let cfg = NetConfig { stun_servers: vec![], turn_servers: vec![] };
        let mut host = HostRtc::new(&cfg).await.unwrap();
        assert!(host.offer.contains("m=application"), "{}", host.offer);
        let mut client = ClientRtc::answer(&cfg, &host.offer).await.unwrap();
        host.accept_answer(&client.answer).await.unwrap();

        let opened_host = host.opened.take().unwrap();
        let mut h = tokio::time::timeout(Duration::from_secs(15), opened_host).await.expect("host abriu").unwrap();
        let mut c = tokio::time::timeout(Duration::from_secs(15), &mut client.opened).await.expect("cliente abriu").unwrap();

        c.tx.send(Frame::Text("oi".into())).unwrap();
        assert_eq!(tokio::time::timeout(Duration::from_secs(5), h.rx.recv()).await.unwrap(), Some(Frame::Text("oi".into())));
        h.tx.send(Frame::Binary(vec![1, 2, 3])).unwrap();
        assert_eq!(tokio::time::timeout(Duration::from_secs(5), c.rx.recv()).await.unwrap(), Some(Frame::Binary(vec![1, 2, 3])));
        host.close().await;
        client.close().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn garbage_descriptions_are_rejected() {
        let cfg = NetConfig { stun_servers: vec![], turn_servers: vec![] };
        assert!(ClientRtc::answer(&cfg, "isto não é sdp").await.is_err());
        let host = HostRtc::new(&cfg).await.unwrap();
        assert!(host.accept_answer("lixo").await.is_err());
        host.close().await;
    }
}
