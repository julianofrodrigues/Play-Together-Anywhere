//! Conexão WebRTC com **um** amigo que assiste.
//!
//! Cada amigo tem a sua conexão, com as trilhas de vídeo e áudio
//! compartilhadas da transmissão (`media.rs`) e um canal de dados "input" que
//! traz de volta as manetes dele.
//!
//! O canal "input" é não confiável e sem ordem (sem retransmissão): um pacote
//! de controle perdido é logo substituído pelo próximo, e assim um pacote
//! atrasado nunca segura os seguintes. Cada mensagem tem 17 bytes: o número da
//! manete local de quem assiste (0 a 3) e o pacote de 16 bytes de
//! `protocol.rs`.
//!
//! (v0.5.3) O mesmo canal aceita também **mensagens de texto** curtas (JSON) com
//! pedidos de quem assiste, como o limite de taxa de vídeo do perfil escolhido
//! no Remote Play do celular: `{"type":"maxBitrate","bps":4000000}` (ou
//! `"bps":null` para tirar o limite). Versões antigas ignoram texto nesse canal,
//! então PCs e celulares de versões diferentes continuam se entendendo.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::MediaEngine;
use webrtc::api::setting_engine::SettingEngine;
use webrtc::api::APIBuilder;
use webrtc::data_channel::data_channel_init::RTCDataChannelInit;
use webrtc::data_channel::data_channel_message::DataChannelMessage;
use webrtc::data_channel::data_channel_state::RTCDataChannelState;
use webrtc::data_channel::RTCDataChannel;
use webrtc::ice::mdns::MulticastDnsMode;
use webrtc::interceptor::registry::Registry;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::rtcp::payload_feedbacks::full_intra_request::FullIntraRequest;
use webrtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
use webrtc::rtcp::receiver_report::ReceiverReport;
use webrtc::track::track_local::TrackLocal;

use super::congestion::LossController;
use super::media::MediaPipeline;
use crate::controllers::{Credential, Hub, JoinRequest, LinkKind, ServerMsg};
use crate::gamepad::PadKind;
use crate::protocol::PACKET_LEN;
use crate::rtc::NetConfig;
use super::touch::PointerEvent;

pub const INPUT_LABEL: &str = "input";
/// Manetes ligadas ao aparelho de quem assiste: números 0 a 3 no canal "input".
pub const MAX_LOCAL_PADS: usize = 4;
/// (v0.5.4) Números 4 a 7: celulares pareados (pela página do controle) no aparelho de quem
/// assiste e repassados por ele (`Hub::set_relay`). O slot N de lá chega como o número 3 + N.
pub const RELAY_PAD_BASE: usize = MAX_LOCAL_PADS;
/// Total de números de manete aceitos no canal "input".
pub const MAX_VIEWER_PADS: usize = MAX_LOCAL_PADS + 4;
const GATHER_TIMEOUT: Duration = Duration::from_secs(6);

/// (v0.5.3) Maior mensagem de texto aceita no canal "input" (pedidos de quem assiste).
pub const MAX_CONTROL_LEN: usize = 256;
/// (v0.5.4) Faixa aceita para a largura máxima pedida por quem assiste.
pub const MIN_VIEWER_WIDTH: u32 = 640;
pub const MAX_VIEWER_WIDTH: u32 = 7680;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewerEvent {
    /// A imagem começou a chegar ao amigo.
    Connected,
    /// A conexão caiu (rede, firewall).
    Failed,
    Closed,
    /// (v0.5.3) Quem assiste pediu um limite de taxa de vídeo, em bit/s (`None` = sem limite).
    /// O valor ainda não foi validado: `StreamService` limita a faixa e a frequência.
    MaxBitrate(Option<u32>),
    /// (v0.5.4) Quem assiste pediu uma largura máxima de imagem (tela pequena ou
    /// decodificador fraco). `None` = sem limite. Já vem dentro da faixa aceita.
    MaxWidth(Option<u32>),
    /// (v0.5.4) Limite automático pela perda relatada pelo receptor (RTCP). `None` = a rede
    /// aguenta a taxa da rota.
    Congestion(Option<u32>),
    /// (v0.5.5) O mouse de quem assiste tocou na tela transmitida (`touch.rs`). Ainda não foi
    /// autorizado: `StreamService` confere a permissão do dono do celular e a fonte da transmissão.
    Pointer(PointerEvent),
}

/// Pedidos em texto (JSON) de quem assiste, no canal "input".
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Control {
    MaxBitrate { bps: Option<u32> },
    MaxWidth { px: Option<u32> },
    Pointer(PointerEvent),
}

/// (v0.5.5) Mensagem de texto de quem transmite para quem assiste, no mesmo canal "input":
/// o que este aparelho aceita. Reenviada a cada `CAPS_INTERVAL`, porque o canal não retransmite.
/// `{"type":"caps","touch":true}`: o mouse pode tocar na tela (o dono do celular permitiu).
pub fn caps_message(touch: bool) -> String {
    format!(r#"{{"type":"caps","touch":{touch}}}"#)
}

/// (v0.5.6) 1 s (era 2 s): o player desliga o mouse depois de 6,5 s sem aviso (`CAPS_TIMEOUT_MS`),
/// e o canal não retransmite. Com 1 s, só 6 avisos perdidos seguidos derrubam o mouse, em vez de 3.
pub const CAPS_INTERVAL: Duration = Duration::from_secs(1);

/// (v0.5.3) Lê um pedido de quem assiste. Texto grande demais, JSON inválido ou pedido
/// desconhecido devolve `None` (é ignorado, como os pacotes de manete fora do formato).
pub fn parse_control(data: &[u8]) -> Option<ViewerEvent> {
    if data.len() > MAX_CONTROL_LEN {
        return None;
    }
    match serde_json::from_slice::<Control>(data).ok()? {
        Control::MaxBitrate { bps } => Some(ViewerEvent::MaxBitrate(bps.filter(|&b| b > 0))),
        // (v0.5.4) Zero = sem limite; fora da faixa é limitado (nunca abaixo de 640 px).
        Control::MaxWidth { px } => {
            Some(ViewerEvent::MaxWidth(px.filter(|&p| p > 0).map(|p| p.clamp(MIN_VIEWER_WIDTH, MAX_VIEWER_WIDTH))))
        }
        Control::Pointer(p) => Some(ViewerEvent::Pointer(p)),
    }
}

pub type ViewerEventFn = Arc<dyn Fn(ViewerEvent) + Send + Sync>;

enum PadConn {
    Free,
    Joined(u64, UnboundedReceiver<ServerMsg>),
    /// O dono do PC desconectou esta manete: não entra de novo nesta conexão.
    Kicked,
}

/// Leva as manetes de quem assiste para os controles virtuais deste PC.
pub struct InputRouter {
    hub: Arc<Hub>,
    name: String,
    client_prefix: String,
    link: LinkKind,
    /// Se quem assiste já é um jogador desta sala (amigo conectado), a manete 1
    /// dele continua no mesmo slot, sem ocupar outro.
    ///
    /// (v0.5.8) Guarda o `client_id` do aparelho na sala, não o número da conexão. Ao sair da
    /// sala e voltar (ou reconectar depois de o Wi-Fi piscar), a sala dá uma conexão nova ao
    /// mesmo `client_id`; com o número fixo, os toques do Remote Play iam para a conexão antiga,
    /// que não existe mais, e eram descartados em silêncio ("o controle da tela parou").
    existing: Option<String>,
    pads: Mutex<Vec<PadConn>>,
    /// Última sequência aplicada de cada manete (descarta pacotes que chegam fora de ordem).
    last_seq: Mutex<[Option<u16>; MAX_VIEWER_PADS]>,
    /// (v0.6.0) Quem assiste é uma TV: nenhuma mensagem do canal "input" vira controle.
    disabled: bool,
}

impl InputRouter {
    /// (v0.6.0) Roteador que descarta tudo (TVs só assistem).
    pub fn disabled(hub: Arc<Hub>) -> Self {
        let mut r = Self::new(hub, "TV", "tv", LinkKind::Lan, None);
        r.disabled = true;
        r
    }

    pub fn new(hub: Arc<Hub>, viewer_name: &str, viewer_key: &str, link: LinkKind, existing: Option<u64>) -> Self {
        let key: String = viewer_key.chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect();
        let existing = existing.and_then(|conn| hub.client_of(conn));
        Self {
            hub,
            name: viewer_name.to_owned(),
            client_prefix: format!("stream-{key}"),
            link,
            existing,
            pads: Mutex::new((0..MAX_VIEWER_PADS).map(|_| PadConn::Free).collect()),
            last_seq: Mutex::new([None; MAX_VIEWER_PADS]),
            disabled: false,
        }
    }

    /// Aplica uma mensagem do canal "input". Mensagens fora do formato são ignoradas.
    pub fn apply(&self, msg: &[u8]) {
        if self.disabled || msg.len() != PACKET_LEN + 1 || msg[0] as usize >= MAX_VIEWER_PADS {
            return;
        }
        let idx = msg[0] as usize;
        let packet = &msg[1..];
        // (v0.4.3) O canal "input" não garante ordem. Um pacote antigo (alavanca
        // inclinada) que chega depois de um novo (alavanca solta) deixaria a
        // alavanca "presa" até o próximo reenvio, o que parecia drift. Pacotes
        // mais velhos que o último já aplicado são descartados.
        if self.is_stale(idx, packet) {
            return;
        }
        if idx == 0 {
            if let Some(conn) = self.existing.as_deref().and_then(|c| self.hub.conn_of(c)) {
                // (v0.4.4) Mesmo slot da sessão da sala: a transmissão tem prioridade,
                // senão o reenvio de 1 s da sessão "soltava" o botão segurado.
                self.hub.apply_stream_input(conn, packet);
                // (v0.5.8) Voltou para a sala: o slot provisório (abaixo) não fica de fantasma.
                let mut pads = self.pads.lock().unwrap_or_else(|p| p.into_inner());
                if let PadConn::Joined(old, _) = &pads[0] {
                    self.hub.leave(*old);
                    pads[0] = PadConn::Free;
                }
                return;
            }
            // (v0.5.8) Fora da sala agora (saiu ou está reconectando): a manete 1 ganha um
            // slot próprio, como a de quem só assiste, em vez de ser descartada.
        }
        let mut pads = self.pads.lock().unwrap_or_else(|p| p.into_inner());
        if let PadConn::Joined(_, rx) = &mut pads[idx] {
            while let Ok(m) = rx.try_recv() {
                if matches!(m, ServerMsg::Kicked { .. }) {
                    pads[idx] = PadConn::Kicked;
                    return;
                }
            }
        }
        match &pads[idx] {
            PadConn::Joined(conn, _) => {
                self.hub.apply_input(*conn, packet);
            }
            PadConn::Kicked => {}
            PadConn::Free => {
                let (tx, rx) = unbounded_channel();
                let name = if idx == 0 {
                    self.name.clone()
                } else if idx >= RELAY_PAD_BASE {
                    // (v0.5.4) Celular repassado por quem assiste: "Ana#4821 📱1".
                    pad_name(&self.name, &format!(" 📱{}", idx - RELAY_PAD_BASE + 1))
                } else {
                    pad_name(&self.name, &format!(" ({})", idx + 1))
                };
                let req = JoinRequest {
                    credential: Credential::Approved,
                    client_id: format!("{}-{idx}", self.client_prefix),
                    name,
                    mode: PadKind::Xinput,
                    link: self.link,
                };
                // Sala cheia: a manete fica sem slot (o pacote é descartado).
                if let Ok(j) = self.hub.join(req, tx) {
                    self.hub.apply_input(j.conn_id, packet);
                    pads[idx] = PadConn::Joined(j.conn_id, rx);
                }
            }
        }
    }

    /// `true` se `packet` (16 bytes) é mais velho que o último da manete `idx`.
    ///
    /// A sequência é um u16 que dá a volta; a diferença com sinal entre -64 e -1
    /// conta como "chegou atrasado". Qualquer outra diferença (inclusive um
    /// salto grande, como depois de reiniciar o contador) é aceita, para nunca
    /// travar uma manete por engano.
    fn is_stale(&self, idx: usize, packet: &[u8]) -> bool {
        let seq = u16::from_le_bytes([packet[14], packet[15]]);
        let mut last = self.last_seq.lock().unwrap_or_else(|p| p.into_inner());
        let stale = last[idx].is_some_and(|prev| (-64..0).contains(&(seq.wrapping_sub(prev) as i16)));
        if !stale {
            last[idx] = Some(seq);
        }
        stale
    }

    /// Libera os slots que esta conexão ocupou.
    pub fn close(&self) {
        let mut pads = self.pads.lock().unwrap_or_else(|p| p.into_inner());
        for p in pads.iter_mut() {
            if let PadConn::Joined(conn, _) = p {
                self.hub.leave(*conn);
            }
            *p = PadConn::Free;
        }
    }
}

/// Nome do slot com um sufixo que sempre aparece (o hub corta nomes acima de 24 caracteres).
fn pad_name(base: &str, suffix: &str) -> String {
    let room = 24usize.saturating_sub(suffix.chars().count());
    format!("{}{suffix}", base.chars().take(room).collect::<String>())
}

fn rtc_err(e: webrtc::Error) -> String {
    format!("Falha na transmissão: {e}")
}

pub struct ViewerConn {
    pc: Arc<RTCPeerConnection>,
    pub offer: String,
    inputs: Arc<InputRouter>,
    dc: Arc<RTCDataChannel>,
    /// (v0.5.5) Valor atual de "o mouse pode tocar na tela" (veja `caps_message`).
    touch: Arc<AtomicBool>,
}

impl ViewerConn {
    pub async fn new(cfg: &NetConfig, media: &Arc<MediaPipeline>, inputs: InputRouter, on_event: ViewerEventFn) -> Result<Self, String> {
        let mut engine = MediaEngine::default();
        engine.register_default_codecs().map_err(rtc_err)?;
        let registry = register_default_interceptors(Registry::new(), &mut engine).map_err(rtc_err)?;
        let mut settings = SettingEngine::default();
        // O WebView2 esconde o IP local atrás de um nome ".local" (mDNS); isto permite resolvê-lo.
        settings.set_ice_multicast_dns_mode(MulticastDnsMode::QueryOnly);
        let api = APIBuilder::new()
            .with_media_engine(engine)
            .with_interceptor_registry(registry)
            .with_setting_engine(settings)
            .build();
        let config = RTCConfiguration { ice_servers: cfg.ice_servers(), ..Default::default() };
        let pc = Arc::new(api.new_peer_connection(config).await.map_err(rtc_err)?);

        // As mesmas trilhas vão para todos os amigos.
        let video_sender = pc.add_track(media.video.clone() as Arc<dyn TrackLocal + Send + Sync>).await.map_err(rtc_err)?;
        let audio_sender = pc.add_track(media.audio.clone() as Arc<dyn TrackLocal + Send + Sync>).await.map_err(rtc_err)?;

        // Pedido de quadro-chave do receptor (perda de pacote, entrada no meio do fluxo).
        // (v0.5.4) E os relatórios de recepção (RTCP RR): a perda que o receptor vê ajusta a
        // taxa desta conexão (`LossController`), em vez de mandar 20 Mbit/s fixos para um Wi-Fi
        // que não aguenta (atraso alto e quadros perdidos).
        let m = media.clone();
        let congestion = on_event.clone();
        tokio::spawn(async move {
            let mut ctl = LossController::new(m.route_bitrate());
            let mut last_cap = None;
            while let Ok((packets, _)) = video_sender.read_rtcp().await {
                for p in packets {
                    let any = p.as_any();
                    if any.is::<PictureLossIndication>() || any.is::<FullIntraRequest>() {
                        m.request_keyframe();
                    } else if let Some(rr) = any.downcast_ref::<ReceiverReport>() {
                        for r in &rr.reports {
                            if ctl.on_report(r.fraction_lost, Instant::now()) && ctl.cap() != last_cap {
                                last_cap = ctl.cap();
                                congestion(ViewerEvent::Congestion(last_cap));
                            }
                        }
                    }
                }
            }
        });
        // O RTCP do áudio também precisa ser lido para os interceptadores funcionarem.
        tokio::spawn(async move { while audio_sender.read_rtcp().await.is_ok() {} });

        let inputs = Arc::new(inputs);
        let dc = pc
            .create_data_channel(
                INPUT_LABEL,
                Some(RTCDataChannelInit { ordered: Some(false), max_retransmits: Some(0), ..Default::default() }),
            )
            .await
            .map_err(rtc_err)?;
        // (v0.5.5) O que este aparelho aceita (hoje: mouse tocando a tela). Mandado ao abrir o canal
        // e a cada `CAPS_INTERVAL`, porque o canal não retransmite e a permissão pode mudar.
        let touch = Arc::new(AtomicBool::new(false));
        {
            let (dc, touch) = (dc.clone(), touch.clone());
            dc.clone().on_open(Box::new(move || {
                let (dc, touch) = (dc.clone(), touch.clone());
                Box::pin(async move {
                    let _ = dc.send_text(caps_message(touch.load(Ordering::Relaxed))).await;
                })
            }));
        }
        {
            let (dc, touch, pc) = (dc.clone(), touch.clone(), Arc::downgrade(&pc));
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(CAPS_INTERVAL).await;
                    let Some(pc) = pc.upgrade() else { break };
                    if matches!(pc.connection_state(), RTCPeerConnectionState::Closed | RTCPeerConnectionState::Failed) {
                        break;
                    }
                    if dc.ready_state() == RTCDataChannelState::Open {
                        let _ = dc.send_text(caps_message(touch.load(Ordering::Relaxed))).await;
                    }
                }
            });
        }
        let router = inputs.clone();
        let control = on_event.clone();
        dc.on_message(Box::new(move |m: DataChannelMessage| {
            if !m.is_string {
                router.apply(&m.data);
            } else if let Some(ev) = parse_control(&m.data) {
                // (v0.5.3) Pedido de quem assiste (perfil de taxa do Remote Play).
                control(ev);
            }
            Box::pin(async {})
        }));

        let m = media.clone();
        pc.on_peer_connection_state_change(Box::new(move |s: RTCPeerConnectionState| {
            match s {
                RTCPeerConnectionState::Connected => {
                    // Quem acabou de entrar precisa de um quadro-chave para começar a decodificar.
                    m.request_keyframe();
                    on_event(ViewerEvent::Connected);
                }
                RTCPeerConnectionState::Failed => on_event(ViewerEvent::Failed),
                RTCPeerConnectionState::Closed => on_event(ViewerEvent::Closed),
                _ => {}
            }
            Box::pin(async {})
        }));

        let offer = pc.create_offer(None).await.map_err(rtc_err)?;
        let mut gathered = pc.gathering_complete_promise().await;
        pc.set_local_description(offer).await.map_err(rtc_err)?;
        let _ = tokio::time::timeout(GATHER_TIMEOUT, gathered.recv()).await;
        let offer = pc.local_description().await.map(|d| d.sdp).ok_or("Falha ao preparar a transmissão.")?;
        Ok(Self { pc, offer, inputs, dc, touch })
    }

    /// (v0.5.5) Diz a quem assiste se o mouse pode tocar na tela (o dono do celular decide).
    pub async fn set_touch(&self, on: bool) {
        if self.touch.swap(on, Ordering::Relaxed) != on && self.dc.ready_state() == RTCDataChannelState::Open {
            let _ = self.dc.send_text(caps_message(on)).await;
        }
    }

    pub async fn accept_answer(&self, sdp: &str) -> Result<(), String> {
        let answer = RTCSessionDescription::answer(sdp.to_owned()).map_err(|_| "Resposta de transmissão inválida.".to_string())?;
        self.pc.set_remote_description(answer).await.map_err(rtc_err)
    }

    /// Fecha a conexão e libera os slots das manetes deste amigo.
    pub async fn stop(&self) {
        self.inputs.close();
        let _ = self.pc.close().await;
    }
}

impl Drop for ViewerConn {
    fn drop(&mut self) {
        self.inputs.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::MockBackend;
    use crate::protocol::{buttons, InputPacket, PadState};

    /// Nomes nos slots ocupados, em ordem alfabética (a ordem dos slots é do hub).
    fn names(hub: &Hub) -> Vec<String> {
        let mut v: Vec<_> = hub.snapshot().slots.iter().filter_map(|s| s.device.as_ref().map(|d| d.name.clone())).collect();
        v.sort();
        v
    }

    fn packet(pad: u8, b: u16) -> Vec<u8> {
        let mut v = vec![pad];
        v.extend_from_slice(&InputPacket { flags: 1, state: PadState { buttons: b, ..Default::default() }, seq: 0 }.encode());
        v
    }

    #[test]
    fn each_local_pad_gets_its_own_slot_and_leaves_on_close() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let r = InputRouter::new(hub.clone(), "Ana#4821", &"ab".repeat(32), LinkKind::Lan, None);
        r.apply(&packet(0, buttons::A));
        r.apply(&packet(1, buttons::B));
        r.apply(&packet(1, buttons::X));
        assert_eq!(names(&hub), ["Ana#4821", "Ana#4821 (2)"]);
        assert_eq!(backend.handles()[0].state().buttons, buttons::A);
        assert_eq!(backend.handles()[1].state().buttons, buttons::X);
        r.close();
        assert!(hub.snapshot().slots.iter().all(|s| s.device.is_none()));
    }

    fn packet_seq(pad: u8, b: u16, seq: u16) -> Vec<u8> {
        let mut v = vec![pad];
        v.extend_from_slice(&InputPacket { flags: 1, state: PadState { buttons: b, ..Default::default() }, seq }.encode());
        v
    }

    #[test]
    fn late_packets_do_not_overwrite_newer_ones() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let r = InputRouter::new(hub.clone(), "Ana#4821", "k", LinkKind::Lan, None);
        r.apply(&packet_seq(0, buttons::A, 10));
        r.apply(&packet_seq(0, 0, 12)); // soltou
        r.apply(&packet_seq(0, buttons::A, 11)); // pacote velho chegou atrasado
        assert_eq!(backend.handles()[0].state().buttons, 0);
        // Salto grande (contador reiniciado do outro lado) não trava a manete.
        r.apply(&packet_seq(0, buttons::Y, 40000));
        assert_eq!(backend.handles()[0].state().buttons, buttons::Y);
        // Volta de 65535 para 1 (a sequência é u16) continua sendo "novo".
        r.apply(&packet_seq(0, buttons::B, 65535));
        r.apply(&packet_seq(0, buttons::X, 1));
        assert_eq!(backend.handles()[0].state().buttons, buttons::X);
    }

    #[test]
    fn two_viewers_get_separate_slots() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let ana = InputRouter::new(hub.clone(), "Ana#4821", &"a".repeat(64), LinkKind::Lan, None);
        let beto = InputRouter::new(hub.clone(), "Beto#1111", &"b".repeat(64), LinkKind::Internet, None);
        ana.apply(&packet(0, buttons::A));
        beto.apply(&packet(0, buttons::B));
        assert_eq!(names(&hub), ["Ana#4821", "Beto#1111"]);
        // Um sai; o outro continua jogando.
        ana.close();
        beto.apply(&packet(0, buttons::Y));
        assert_eq!(hub.snapshot().slots.iter().filter(|s| s.device.is_some()).count(), 1);
        assert_eq!(backend.handles()[1].state().buttons, buttons::Y);
    }

    /// (v0.5.3) Pedido de limite de taxa do Remote Play, em texto no canal "input".
    #[test]
    fn control_messages_are_parsed_and_garbage_ignored() {
        assert_eq!(parse_control(br#"{"type":"maxBitrate","bps":4000000}"#), Some(ViewerEvent::MaxBitrate(Some(4_000_000))));
        assert_eq!(parse_control(br#"{"type":"maxBitrate","bps":null}"#), Some(ViewerEvent::MaxBitrate(None)));
        assert_eq!(parse_control(br#"{"type":"maxBitrate","bps":0}"#), Some(ViewerEvent::MaxBitrate(None)), "zero = sem limite");
        // Pedido desconhecido, número negativo ou grande demais para u32, JSON quebrado e texto enorme.
        assert_eq!(parse_control(br#"{"type":"kickEveryone"}"#), None);
        assert_eq!(parse_control(br#"{"type":"maxBitrate","bps":-5}"#), None);
        assert_eq!(parse_control(br#"{"type":"maxBitrate","bps":99999999999}"#), None);
        assert_eq!(parse_control(b"{ x"), None);
        let big = format!(r#"{{"type":"maxBitrate","bps":1000000,"pad":"{}"}}"#, "a".repeat(MAX_CONTROL_LEN));
        assert_eq!(parse_control(big.as_bytes()), None);
    }

    /// (v0.5.4) Largura máxima pedida por quem assiste (tela pequena ou decodificador fraco).
    #[test]
    fn max_width_requests_are_clamped_and_garbage_ignored() {
        assert_eq!(parse_control(br#"{"type":"maxWidth","px":1920}"#), Some(ViewerEvent::MaxWidth(Some(1920))));
        assert_eq!(parse_control(br#"{"type":"maxWidth","px":null}"#), Some(ViewerEvent::MaxWidth(None)));
        assert_eq!(parse_control(br#"{"type":"maxWidth","px":0}"#), Some(ViewerEvent::MaxWidth(None)));
        assert_eq!(parse_control(br#"{"type":"maxWidth","px":10}"#), Some(ViewerEvent::MaxWidth(Some(MIN_VIEWER_WIDTH))));
        assert_eq!(parse_control(br#"{"type":"maxWidth","px":99999}"#), Some(ViewerEvent::MaxWidth(Some(MAX_VIEWER_WIDTH))));
        assert_eq!(parse_control(br#"{"type":"maxWidth","px":"1920"}"#), None);
        assert_eq!(parse_control(br#"{"type":"maxWidth","px":-1}"#), None);
        // Um amigo não consegue disparar o controle automático de congestionamento por texto.
        assert_eq!(parse_control(br#"{"type":"congestion","bps":1}"#), None);
    }

    /// (v0.5.5) Mouse do PC tocando a tela do celular: o formato do player vira um evento.
    #[test]
    fn pointer_messages_are_parsed_and_malformed_ones_ignored() {
        use super::super::touch::PointerAction;
        let down = parse_control(br#"{"type":"pointer","id":1,"action":"down","x":0.25,"y":0.75,"pressure":0.5}"#);
        assert_eq!(
            down,
            Some(ViewerEvent::Pointer(PointerEvent { id: 1, action: PointerAction::Down, x: 0.25, y: 0.75, pressure: 0.5, dx: 0.0, dy: 0.0 }))
        );
        assert!(matches!(
            parse_control(br#"{"type":"pointer","action":"scroll","x":0.5,"y":0.5,"dy":-0.2}"#),
            Some(ViewerEvent::Pointer(PointerEvent { action: PointerAction::Scroll, .. }))
        ));
        assert_eq!(parse_control(br#"{"type":"pointer","action":"tap","x":0.5,"y":0.5}"#), None, "ação desconhecida");
        assert_eq!(parse_control(br#"{"type":"pointer","action":"down","x":"a","y":0.5}"#), None);
        assert_eq!(parse_control(br#"{"type":"pointer","action":"down","y":0.5}"#), None, "falta o x");
        assert_eq!(parse_control(br#"{"type":"pointer","id":300,"action":"down","x":0,"y":0}"#), None, "id fora de u8");
    }

    /// (v0.5.5) O aviso "o mouse pode tocar" é JSON válido e curto.
    #[test]
    fn caps_message_is_valid_json() {
        for on in [true, false] {
            let v: serde_json::Value = serde_json::from_str(&caps_message(on)).unwrap();
            assert_eq!(v["type"], "caps");
            assert_eq!(v["touch"], on);
        }
    }

    #[test]
    fn malformed_messages_are_ignored() {
        let hub = Arc::new(Hub::new(Arc::new(MockBackend::default())));
        let r = InputRouter::new(hub.clone(), "Ana#4821", "k", LinkKind::Internet, None);
        // Tamanho errado e número de manete fora de 0 a 7: nenhum slot é ocupado.
        r.apply(&[0u8; 16]);
        r.apply(&[0u8; 18]);
        r.apply(&packet(MAX_VIEWER_PADS as u8, buttons::A));
        r.apply(&packet(255, buttons::A));
        assert!(hub.snapshot().slots.iter().all(|s| s.device.is_none()));
    }

    /// (v0.5.4) REGRESSÃO multi-dispositivo: celulares pareados pela web no aparelho de quem
    /// assiste chegam como manetes 4 a 7 e ganham slots próprios, com nome identificável. A sala
    /// continua limitada a 4 jogadores no total, e fechar a conexão libera tudo.
    #[test]
    fn relayed_phones_of_the_viewer_get_their_own_slots() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let r = InputRouter::new(hub.clone(), "Tablet#1234", "k", LinkKind::Lan, None);
        r.apply(&packet(0, buttons::A)); // o toque do próprio tablet
        r.apply(&packet(RELAY_PAD_BASE as u8, buttons::B)); // celular no slot 1 do tablet
        r.apply(&packet(RELAY_PAD_BASE as u8 + 3, buttons::X)); // celular no slot 4 do tablet
        assert_eq!(names(&hub), ["Tablet#1234", "Tablet#1234 📱1", "Tablet#1234 📱4"]);
        assert_eq!(backend.handles()[1].state().buttons, buttons::B);
        assert_eq!(backend.handles()[2].state().buttons, buttons::X);
        // Mais um celular ocupa o 4º slot; o quinto aparelho não entra (sala cheia).
        r.apply(&packet(RELAY_PAD_BASE as u8 + 1, buttons::Y));
        r.apply(&packet(1, buttons::Y));
        assert_eq!(hub.snapshot().slots.iter().filter(|s| s.device.is_some()).count(), 4);
        r.close();
        assert!(hub.snapshot().slots.iter().all(|s| s.device.is_none()));
    }

    #[test]
    fn four_viewers_of_different_origins_all_get_to_play() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let room = |id: &str, name: &str| {
            let (tx, rx) = unbounded_channel();
            let j = hub
                .join(
                    JoinRequest {
                        credential: Credential::Approved,
                        client_id: id.into(),
                        name: name.into(),
                        mode: PadKind::Xinput,
                        link: LinkKind::Lan,
                    },
                    tx,
                )
                .unwrap();
            (j.conn_id, rx)
        };
        let (a, _ra) = room("peer-a", "Ana#1111");
        let (b, _rb) = room("peer-b", "Beto#2222");
        let (c, _rc) = room("peer-c", "Cris#3333");
        let ra = InputRouter::new(hub.clone(), "Ana#1111", &"a".repeat(64), LinkKind::Lan, Some(a));
        let rb = InputRouter::new(hub.clone(), "Beto#2222", &"b".repeat(64), LinkKind::Internet, Some(b));
        let rc = InputRouter::new(hub.clone(), "Cris#3333", &"c".repeat(64), LinkKind::Lan, Some(c));
        // O quarto assiste sem estar na sala (sem slot próprio ainda).
        let rd = InputRouter::new(hub.clone(), "Duda#4444", &"d".repeat(64), LinkKind::Internet, None);
        ra.apply(&packet(0, buttons::A));
        rb.apply(&packet(0, buttons::B));
        rc.apply(&packet(0, buttons::X));
        rd.apply(&packet(0, buttons::Y));
        let mut got: Vec<u16> = backend.plugged().iter().map(|h| h.state().buttons).collect();
        got.sort();
        let mut want = vec![buttons::A, buttons::B, buttons::X, buttons::Y];
        want.sort();
        assert_eq!(got, want);
    }

    #[test]
    fn slot_names_keep_the_suffix_even_with_long_nicks() {
        assert_eq!(pad_name("Ana#4821", " (2)"), "Ana#4821 (2)");
        let long = pad_name(&format!("{}#1234", "x".repeat(20)), " 📱3");
        assert_eq!(long.chars().count(), 24);
        assert!(long.ends_with(" 📱3"));
    }

    #[test]
    fn friend_already_in_the_room_keeps_his_slot() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let (tx, _rx) = unbounded_channel();
        let joined = hub
            .join(
                JoinRequest {
                    credential: Credential::Approved,
                    client_id: "peer-x".into(),
                    name: "Ana#4821".into(),
                    mode: PadKind::Xinput,
                    link: LinkKind::Lan,
                },
                tx,
            )
            .unwrap();
        let r = InputRouter::new(hub.clone(), "Ana#4821", "k", LinkKind::Lan, Some(joined.conn_id));
        r.apply(&packet(0, buttons::Y));
        assert_eq!(hub.snapshot().slots.iter().filter(|s| s.device.is_some()).count(), 1);
        assert_eq!(backend.handles()[0].state().buttons, buttons::Y);
    }

    /// (v0.5.8) REPRODUÇÃO de "saí da sala, voltei e o controle da tela parou": o amigo sai da
    /// sala e entra de novo com a transmissão aberta. A sala dá uma conexão nova ao mesmo
    /// aparelho; os toques do Remote Play têm de chegar à conexão nova, no mesmo slot.
    #[test]
    fn touches_follow_the_friend_after_leaving_and_rejoining_the_room() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let join = || {
            let (tx, rx) = unbounded_channel();
            let req = JoinRequest {
                credential: Credential::Approved,
                client_id: "peer-tablet".into(),
                name: "Tablet#1234".into(),
                mode: PadKind::Xinput,
                link: LinkKind::Lan,
            };
            (hub.join(req, tx).unwrap(), rx)
        };
        let (first, _rx1) = join();
        let r = InputRouter::new(hub.clone(), "Tablet#1234", "k", LinkKind::Lan, Some(first.conn_id));
        r.apply(&packet_seq(0, buttons::A, 1));
        assert_eq!(backend.handles()[0].state().buttons, buttons::A);

        // Saiu da sala: enquanto está fora, o toque ganha um slot provisório (não some).
        hub.leave(first.conn_id);
        r.apply(&packet_seq(0, buttons::B, 2));
        assert_eq!(names(&hub), ["Tablet#1234"], "slot provisório com o nome dele");

        // Voltou: conexão nova, mesmo aparelho. O toque vai para ela e o provisório sai.
        let (second, _rx2) = join();
        assert_ne!(second.conn_id, first.conn_id);
        r.apply(&packet_seq(0, buttons::X, 3));
        assert_eq!(hub.snapshot().slots.iter().filter(|s| s.device.is_some()).count(), 1, "sem jogador fantasma");
        let pressed: Vec<u16> = backend.plugged().iter().map(|h| h.state().buttons).collect();
        assert_eq!(pressed, [buttons::X]);
    }

    /// (v0.4.4) REPRODUÇÃO do "R2 virando cliques repetidos" no P1: o amigo está na sala
    /// e assiste à transmissão. A sessão da sala reenvia "nada apertado" a cada 1 s.
    /// Esse reenvio não pode soltar o gatilho que a transmissão mantém apertado.
    #[test]
    fn room_heartbeat_does_not_release_a_trigger_held_through_the_stream() {
        let backend = Arc::new(MockBackend::default());
        let hub = Arc::new(Hub::new(backend.clone()));
        let (tx, _rx) = unbounded_channel();
        let joined = hub
            .join(
                JoinRequest {
                    credential: Credential::Approved,
                    client_id: "peer-x".into(),
                    name: "Ana#4821".into(),
                    mode: PadKind::Xinput,
                    link: LinkKind::Lan,
                },
                tx,
            )
            .unwrap();
        let r = InputRouter::new(hub.clone(), "Ana#4821", "k", LinkKind::Lan, Some(joined.conn_id));
        let held = |seq: u16| {
            let mut v = vec![0u8];
            v.extend_from_slice(&InputPacket { flags: 1, state: PadState { rt: 255, ..Default::default() }, seq }.encode());
            v
        };
        r.apply(&held(1));
        assert_eq!(backend.handles()[0].state().rt, 255);
        // Reenvio da sessão da sala com o estado antigo ("nada apertado").
        let neutral = InputPacket { flags: 1, state: PadState::default(), seq: 0 }.encode();
        hub.apply_input(joined.conn_id, &neutral);
        assert_eq!(backend.handles()[0].state().rt, 255, "o R2 continua apertado");
        r.apply(&held(2));
        assert_eq!(backend.handles()[0].state().rt, 255);
    }
}
