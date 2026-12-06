//! Hub dos controles de celular: pareamento, slots P1 a P4 e repasse dos
//! pacotes de entrada para os controles virtuais.
//!
//! Pareamento:
//! - **QR Code**: a URL do QR leva um token aleatório de 128 bits.
//! - **Código**: quem digita o endereço à mão informa um código de 6 dígitos.
//!   Após `MAX_PIN_FAILURES` erros o código é trocado.
//! - Os dois expiram após `PAIRING_TTL`. Quem já entrou continua conectado e
//!   recebe uma chave de retomada (`resume`) para reconectar se o Wi-Fi cair.
//!
//! Prioridade do QR Code: controles pareados via QR ocupam o menor slot livre
//! (P1 primeiro); via código, o maior (P4 primeiro). Com a sala cheia, um
//! celular pareado via QR substitui o último celular que entrou via código.
//!
//! Modo do controle (v0.2.1): cada celular escolhe XInput (Xbox 360) ou
//! D-Input (DualShock 4). O modo inicial vem na URL do WebSocket e as trocas
//! vêm no bit `FLAG_DINPUT` de cada pacote. Trocar o modo recria o controle
//! virtual do slot, no máximo uma vez a cada `MODE_SWITCH_COOLDOWN`, para um
//! celular não conseguir inundar o sistema com controles plugados e removidos.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::{rngs::OsRng, Rng, RngCore};
use serde::Serialize;
use tauri::State;
use tokio::sync::mpsc::UnboundedSender;

use crate::gamepad::{BackendKind, PadBackend, PadKind, VirtualPad};
use crate::protocol::{InputPacket, PadState};

pub const MAX_SLOTS: usize = 4;
pub const PAIRING_TTL: Duration = Duration::from_secs(10 * 60);
pub const MODE_SWITCH_COOLDOWN: Duration = Duration::from_secs(1);
/// (v0.4.4) Depois do último pacote pela transmissão, por quanto tempo a sessão da sala
/// fica sem controlar o mesmo aparelho. O player manda a cada 100 ms no mínimo; com o
/// player minimizado ou fechado, a sessão volta a valer depois deste tempo.
pub const STREAM_INPUT_PRIORITY: Duration = Duration::from_millis(1500);
const MAX_PIN_FAILURES: u32 = 5;
const NAME_MAX: usize = 24;
const CLIENT_ID_MAX: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PairMethod {
    Qr,
    Code,
    /// Amigo aprovado pelo Nick#ID (convite, v0.3.0).
    Friend,
}

/// Como o aparelho chegou ao PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    /// Mesma rede local: conexão direta pelo IP local ("LAN Direta").
    Lan,
    /// WebRTC pela Internet ("Internet P2P").
    Internet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InputSource {
    Touch,
    Gamepad,
}

/// Mensagens do PC para o celular (enviadas como JSON).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ServerMsg {
    #[serde(rename_all = "camelCase")]
    Welcome { slot: u8, resume: String, pad_error: Option<String> },
    Slot { slot: u8 },
    /// Resultado de uma troca de modo (XInput/D-Input).
    #[serde(rename_all = "camelCase")]
    Mode { mode: PadKind, pad_error: Option<String> },
    Kicked { reason: String },
    Error { code: String, message: String },
}

pub enum Credential {
    Token(String),
    Pin(String),
    Resume(String),
    /// O dono do PC aceitou (ou o par é confiável) e a assinatura foi conferida
    /// em `peers.rs`. Nunca vem direto da rede.
    Approved,
}

pub struct JoinRequest {
    pub credential: Credential,
    pub client_id: String,
    pub name: String,
    pub mode: PadKind,
    pub link: LinkKind,
}

#[derive(Debug)]
pub struct Joined {
    pub conn_id: u64,
    pub slot: u8,
    pub resume: String,
    pub pad_error: Option<String>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum JoinError {
    #[error("Código de pareamento inválido ou expirado. Peça um novo QR Code no PC.")]
    BadCredential,
    #[error("Todos os 4 slots estão ocupados.")]
    Full,
    #[error("Identificação do aparelho inválida.")]
    BadClientId,
}

impl JoinError {
    pub fn code(&self) -> &'static str {
        match self {
            JoinError::BadCredential => "bad-credential",
            JoinError::Full => "full",
            JoinError::BadClientId => "bad-client-id",
        }
    }
}

// ---------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------

struct Pairing {
    token: String,
    pin: String,
    expires: Instant,
    expires_at_ms: u64,
    pin_failures: u32,
}

impl Pairing {
    fn active(&self) -> bool {
        Instant::now() < self.expires
    }
}

struct Device {
    client_id: String,
    name: String,
    method: PairMethod,
    link: LinkKind,
    slot: usize,
    source: InputSource,
    /// Modo pedido pelo celular.
    mode: PadKind,
    last_mode_switch: Option<Instant>,
    connected_at_ms: u64,
    /// Ordem de chegada, para escolher quem é substituído.
    joined_seq: u64,
    tx: UnboundedSender<ServerMsg>,
    /// (v0.4.4) Até quando a manete deste aparelho chega pelo canal da transmissão.
    /// Nesse tempo os pacotes da sessão da sala são ignorados (veja `apply_stream_input`).
    stream_until: Option<Instant>,
}

#[derive(Default)]
struct Slot {
    conn: Option<u64>,
    pad: Option<Box<dyn VirtualPad>>,
    /// Tipo do controle virtual atual (ou da última tentativa, se falhou).
    pad_kind: Option<PadKind>,
    pad_error: Option<String>,
    xinput_index: Option<u32>,
}

struct ResumeRecord {
    client_id: String,
    method: PairMethod,
    slot: usize,
}

struct HubState {
    slots: [Slot; MAX_SLOTS],
    devices: HashMap<u64, Device>,
    pairing: Option<Pairing>,
    resume: HashMap<String, ResumeRecord>,
    next_conn: u64,
}

// ---------------------------------------------------------------------------
// Visões para o frontend
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlotView {
    /// 1 a 4.
    pub slot: u8,
    pub device: Option<DeviceView>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub method: PairMethod,
    pub link: LinkKind,
    pub source: InputSource,
    pub mode: PadKind,
    pub connected_at: u64,
    pub virtual_pad: bool,
    pub pad_error: Option<String>,
    pub xinput_index: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PairingView {
    pub pin: String,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HubSnapshot {
    pub slots: Vec<SlotView>,
    pub pairing: Option<PairingView>,
    pub backend: BackendKind,
}

type Listener = Box<dyn Fn(HubSnapshot) + Send + Sync>;

pub struct Hub {
    state: Mutex<HubState>,
    backend: Arc<dyn PadBackend>,
    listener: Mutex<Option<Listener>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

fn random_pin() -> String {
    format!("{:06}", OsRng.gen_range(0..1_000_000))
}

/// Comparação em tempo constante para não vazar o token por tempo de resposta.
fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn sanitize_name(raw: &str) -> String {
    let name: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_MAX)
        .collect::<String>()
        .trim()
        .to_owned();
    if name.is_empty() {
        "Celular".to_owned()
    } else {
        name
    }
}

fn valid_client_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= CLIENT_ID_MAX
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Hub {
    pub fn new(backend: Arc<dyn PadBackend>) -> Self {
        Hub {
            state: Mutex::new(HubState {
                slots: Default::default(),
                devices: HashMap::new(),
                pairing: None,
                resume: HashMap::new(),
                next_conn: 1,
            }),
            backend,
            listener: Mutex::new(None),
        }
    }

    pub fn set_listener(&self, f: impl Fn(HubSnapshot) + Send + Sync + 'static) {
        *self.listener.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(f));
    }

    fn lock(&self) -> MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn notify(&self, snap: HubSnapshot) {
        if let Some(f) = self.listener.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            f(snap);
        }
    }

    fn snapshot_locked(&self, st: &HubState) -> HubSnapshot {
        let slots = st
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| SlotView {
                slot: i as u8 + 1,
                device: s.conn.and_then(|c| st.devices.get(&c)).map(|d| DeviceView {
                    id: d.client_id.clone(),
                    name: d.name.clone(),
                    method: d.method,
                    link: d.link,
                    source: d.source,
                    mode: d.mode,
                    connected_at: d.connected_at_ms,
                    virtual_pad: s.pad.is_some(),
                    pad_error: s.pad_error.clone(),
                    xinput_index: s.xinput_index,
                }),
            })
            .collect();
        let pairing = st
            .pairing
            .as_ref()
            .filter(|p| p.active())
            .map(|p| PairingView { pin: p.pin.clone(), expires_at: p.expires_at_ms });
        HubSnapshot { slots, pairing, backend: self.backend.kind() }
    }

    pub fn snapshot(&self) -> HubSnapshot {
        let st = self.lock();
        self.snapshot_locked(&st)
    }

    /// Executa `f` com o estado travado e avisa o frontend depois de soltar a trava.
    fn mutate<R>(&self, f: impl FnOnce(&mut HubState) -> R) -> R {
        let (result, snap) = {
            let mut st = self.lock();
            let r = f(&mut st);
            (r, self.snapshot_locked(&st))
        };
        self.notify(snap);
        result
    }

    // ----- pareamento -----

    /// Gera novo token e código, invalidando os anteriores. Retorna o token.
    pub fn start_pairing(&self) -> String {
        self.mutate(|st| {
            let token = random_hex(16);
            st.pairing = Some(Pairing {
                token: token.clone(),
                pin: random_pin(),
                expires: Instant::now() + PAIRING_TTL,
                expires_at_ms: now_ms() + PAIRING_TTL.as_millis() as u64,
                pin_failures: 0,
            });
            token
        })
    }

    pub fn stop_pairing(&self) {
        self.mutate(|st| st.pairing = None);
    }

    // ----- slots e virtual pads -----

    /// Garante que o slot tem um controle virtual do tipo `kind`. Um controle
    /// de outro tipo é solto (estado neutro) e desconectado antes.
    fn ensure_pad(&self, slot: &mut Slot, kind: PadKind) {
        if slot.pad.is_some() && slot.pad_kind == Some(kind) {
            return;
        }
        if let Some(mut old) = slot.pad.take() {
            let _ = old.update(&PadState::default());
        }
        slot.pad_kind = Some(kind);
        match self.backend.create(kind) {
            Ok(mut pad) => {
                slot.xinput_index = pad.xinput_index();
                slot.pad = Some(pad);
                slot.pad_error = None;
            }
            Err(e) => {
                slot.pad_error = Some(e);
                slot.xinput_index = None;
            }
        }
    }

    fn release_slot(slot: &mut Slot) {
        slot.conn = None;
        slot.pad = None; // drop desconecta o controle virtual
        slot.pad_kind = None;
        slot.pad_error = None;
        slot.xinput_index = None;
    }

    fn pick_slot(st: &HubState, method: PairMethod, preferred: Option<usize>) -> Option<usize> {
        if let Some(p) = preferred.filter(|&p| p < MAX_SLOTS && st.slots[p].conn.is_none()) {
            return Some(p);
        }
        let mut free = (0..MAX_SLOTS).filter(|&i| st.slots[i].conn.is_none());
        match method {
            PairMethod::Qr | PairMethod::Friend => free.next(),
            PairMethod::Code => free.last(),
        }
    }

    fn kick_locked(st: &mut HubState, conn: u64, reason: &str) -> Option<usize> {
        let dev = st.devices.remove(&conn)?;
        let _ = dev.tx.send(ServerMsg::Kicked { reason: reason.to_owned() });
        Self::release_slot(&mut st.slots[dev.slot]);
        Some(dev.slot)
    }

    pub fn join(&self, req: JoinRequest, tx: UnboundedSender<ServerMsg>) -> Result<Joined, JoinError> {
        if !valid_client_id(&req.client_id) {
            return Err(JoinError::BadClientId);
        }
        let name = sanitize_name(&req.name);

        self.mutate(|st| {
            // 1. Credencial
            let (method, mut preferred) = match &req.credential {
                Credential::Token(t) => match st.pairing.as_ref() {
                    Some(p) if p.active() && ct_eq(&p.token, t) => (PairMethod::Qr, None),
                    _ => return Err(JoinError::BadCredential),
                },
                Credential::Pin(pin) => {
                    let Some(p) = st.pairing.as_mut().filter(|p| p.active()) else {
                        return Err(JoinError::BadCredential);
                    };
                    if !ct_eq(&p.pin, pin.trim()) {
                        p.pin_failures += 1;
                        if p.pin_failures >= MAX_PIN_FAILURES {
                            p.pin = random_pin();
                            p.pin_failures = 0;
                        }
                        return Err(JoinError::BadCredential);
                    }
                    (PairMethod::Code, None)
                }
                Credential::Resume(key) => match st.resume.get(key) {
                    Some(r) if ct_eq(&r.client_id, &req.client_id) => (r.method, Some(r.slot)),
                    _ => return Err(JoinError::BadCredential),
                },
                Credential::Approved => (PairMethod::Friend, None),
            };

            // 2. O mesmo aparelho já conectado (outra aba ou reconexão rápida)
            //    é substituído e mantém o slot.
            let existing = st
                .devices
                .iter()
                .find(|(_, d)| d.client_id == req.client_id)
                .map(|(&c, d)| (c, d.slot));
            if let Some((old, slot)) = existing {
                Self::kick_locked(st, old, "Este celular conectou de novo em outra aba.");
                preferred = Some(slot);
            }

            // 3. Slot
            let slot = match Self::pick_slot(st, method, preferred) {
                Some(s) => s,
                None if method == PairMethod::Qr => {
                    let victim = st
                        .devices
                        .iter()
                        .filter(|(_, d)| d.method == PairMethod::Code)
                        .max_by_key(|(_, d)| d.joined_seq)
                        .map(|(&c, _)| c)
                        .ok_or(JoinError::Full)?;
                    Self::kick_locked(st, victim, "Seu lugar foi dado a um controle pareado via QR Code.")
                        .ok_or(JoinError::Full)?
                }
                None => return Err(JoinError::Full),
            };

            // 4. Registra
            let conn = st.next_conn;
            st.next_conn += 1;
            st.resume.retain(|_, r| r.client_id != req.client_id);
            // Amigos reconectam pelo Nick#ID assinado, não por chave de retomada.
            let resume = if method == PairMethod::Friend { String::new() } else { random_hex(16) };
            if method != PairMethod::Friend {
                st.resume.insert(
                    resume.clone(),
                    ResumeRecord { client_id: req.client_id.clone(), method, slot },
                );
            }
            st.devices.insert(
                conn,
                Device {
                    client_id: req.client_id.clone(),
                    name,
                    method,
                    link: req.link,
                    slot,
                    source: InputSource::Touch,
                    mode: req.mode,
                    last_mode_switch: None,
                    connected_at_ms: now_ms(),
                    joined_seq: conn,
                    tx,
                    stream_until: None,
                },
            );
            st.slots[slot].conn = Some(conn);
            self.ensure_pad(&mut st.slots[slot], req.mode);

            Ok(Joined {
                conn_id: conn,
                slot: slot as u8 + 1,
                resume,
                pad_error: st.slots[slot].pad_error.clone(),
            })
        })
    }

    /// Chamado quando a conexão fecha. Ignora conexões já substituídas.
    pub fn leave(&self, conn: u64) {
        let present = self.lock().devices.contains_key(&conn);
        if present {
            self.mutate(|st| {
                if let Some(dev) = st.devices.remove(&conn) {
                    Self::release_slot(&mut st.slots[dev.slot]);
                }
            });
        }
    }

    /// Aplica um pacote de 16 bytes vindo da sessão do aparelho (WebSocket do
    /// celular ou sessão da sala do amigo). Retorna `false` se o pacote for inválido.
    pub fn apply_input(&self, conn: u64, bytes: &[u8]) -> bool {
        self.apply_input_from(conn, bytes, false)
    }

    /// (v0.4.4) Aplica um pacote que chegou pelo canal "input" da transmissão.
    ///
    /// Por que existe: um amigo que está na sala e assiste à transmissão tem
    /// **dois** caminhos para a mesma manete 1 (o mesmo slot). A sessão da sala
    /// (`friend.rs`) reenvia o último estado a cada 1 s para não cair por
    /// silêncio, e esse estado é o de antes de o player abrir ("nada apertado").
    /// Com o R2 segurado pelo canal da transmissão, a cada segundo chegava um
    /// "soltou" pela sessão: o jogo via cliques repetidos em vez de um botão
    /// segurado. Enquanto a transmissão estiver mandando a manete (a cada 100 ms
    /// no mínimo), a sessão da sala é ignorada para este aparelho.
    pub fn apply_stream_input(&self, conn: u64, bytes: &[u8]) -> bool {
        self.apply_input_from(conn, bytes, true)
    }

    fn apply_input_from(&self, conn: u64, bytes: &[u8], from_stream: bool) -> bool {
        let Ok(packet) = InputPacket::decode(bytes) else {
            return false;
        };
        {
            let mut st = self.lock();
            let Some(dev) = st.devices.get_mut(&conn) else {
                return true;
            };
            let now = Instant::now();
            if from_stream {
                dev.stream_until = Some(now + STREAM_INPUT_PRIORITY);
            } else if dev.stream_until.is_some_and(|t| now < t) {
                // A transmissão manda nesta manete agora: o pacote da sessão é ignorado.
                return true;
            }
        }
        let source = if packet.is_physical() { InputSource::Gamepad } else { InputSource::Touch };
        let wanted = if packet.is_dinput() { PadKind::Dinput } else { PadKind::Xinput };
        let changed = {
            let mut st = self.lock();
            let Some(dev) = st.devices.get_mut(&conn) else {
                return true;
            };
            // (v0.4.3) Um pacote neutro (nada apertado) sem a flag de manete física
            // não derruba um aparelho que já era manete física para "toque". Esse
            // pacote é só o "soltar tudo" de quem perdeu a manete por um instante
            // (janela sem foco, USB reconectando) e fazia o P1 oscilar entre
            // "toque" e "física" na tela.
            let neutral = packet.state == PadState::default();
            let source = if neutral && !packet.is_physical() && dev.source == InputSource::Gamepad {
                InputSource::Gamepad
            } else {
                source
            };
            let mut changed = dev.source != source;
            dev.source = source;
            let slot = dev.slot;

            // Troca de modo, com limite de frequência. Dentro do intervalo,
            // o pedido fica pendente: o próximo pacote depois dele aplica.
            let now = Instant::now();
            let may_switch = dev.last_mode_switch.map_or(true, |t| now.duration_since(t) >= MODE_SWITCH_COOLDOWN);
            if dev.mode != wanted && may_switch {
                dev.mode = wanted;
                dev.last_mode_switch = Some(now);
                let tx = dev.tx.clone();
                self.ensure_pad(&mut st.slots[slot], wanted);
                let pad_error = st.slots[slot].pad_error.clone();
                let _ = tx.send(ServerMsg::Mode { mode: wanted, pad_error });
                changed = true;
            }

            // Os botões têm o mesmo significado nos dois modos, então o
            // controle atual recebe o estado mesmo com uma troca pendente.
            if let Some(pad) = st.slots[slot].pad.as_mut() {
                let _ = pad.update(&packet.state);
            }
            changed
        };
        if changed {
            self.notify(self.snapshot());
        }
        true
    }

    fn conn_by_client(st: &HubState, client_id: &str) -> Option<u64> {
        st.devices.iter().find(|(_, d)| d.client_id == client_id).map(|(&c, _)| c)
    }

    pub fn disconnect(&self, client_id: &str) -> bool {
        self.mutate(|st| {
            let Some(conn) = Self::conn_by_client(st, client_id) else {
                return false;
            };
            Self::kick_locked(st, conn, "Desconectado pelo PC.");
            // Sem retomada: para voltar, precisa parear de novo.
            st.resume.retain(|_, r| r.client_id != client_id);
            true
        })
    }

    /// Move o aparelho para `target` (1 a 4). Se o slot estiver ocupado, troca.
    pub fn move_to(&self, client_id: &str, target: u8) -> Result<(), String> {
        let to = usize::from(target).checked_sub(1).filter(|&t| t < MAX_SLOTS).ok_or("Slot inválido.")?;
        self.mutate(|st| {
            let conn = Self::conn_by_client(st, client_id).ok_or("Controle não encontrado.")?;
            let from = st.devices[&conn].slot;
            if from == to {
                return Ok(());
            }
            let other = st.slots[to].conn;

            // O controle virtual de cada slot fica no slot; só os aparelhos trocam.
            st.slots[to].conn = Some(conn);
            st.slots[from].conn = other;

            for (c, slot) in [(Some(conn), to), (other, from)] {
                let Some(c) = c else {
                    Self::release_slot(&mut st.slots[slot]);
                    continue;
                };
                // Estado neutro: o jogo não pode herdar botões do aparelho anterior.
                if let Some(pad) = st.slots[slot].pad.as_mut() {
                    let _ = pad.update(&PadState::default());
                }
                // Cada aparelho leva o seu modo: o slot troca de tipo se precisar.
                let mode = st.devices.get(&c).map_or(PadKind::Xinput, |d| d.mode);
                self.ensure_pad(&mut st.slots[slot], mode);
                if let Some(d) = st.devices.get_mut(&c) {
                    d.slot = slot;
                    let _ = d.tx.send(ServerMsg::Slot { slot: slot as u8 + 1 });
                    for r in st.resume.values_mut().filter(|r| r.client_id == d.client_id) {
                        r.slot = slot;
                    }
                }
            }
            Ok(())
        })
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn controllers_snapshot(hub: State<'_, Arc<Hub>>) -> HubSnapshot {
    hub.snapshot()
}

#[tauri::command]
pub fn controller_disconnect(hub: State<'_, Arc<Hub>>, id: String) -> bool {
    hub.disconnect(&id)
}

#[tauri::command]
pub fn controller_move(hub: State<'_, Arc<Hub>>, id: String, slot: u8) -> Result<(), String> {
    hub.move_to(&id, slot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::MockBackend;
    use crate::protocol::{buttons, FLAG_DINPUT, FLAG_PHYSICAL_GAMEPAD};
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

    fn hub() -> (Hub, Arc<MockBackend>) {
        let backend = Arc::new(MockBackend::default());
        (Hub::new(backend.clone()), backend)
    }

    fn join_mode(
        hub: &Hub,
        cred: Credential,
        id: &str,
        mode: PadKind,
    ) -> (Result<Joined, JoinError>, UnboundedReceiver<ServerMsg>) {
        let (tx, rx) = unbounded_channel();
        let r = hub.join(
            JoinRequest { credential: cred, client_id: id.into(), name: id.into(), mode, link: LinkKind::Lan },
            tx,
        );
        (r, rx)
    }

    fn join(hub: &Hub, cred: Credential, id: &str) -> (Result<Joined, JoinError>, UnboundedReceiver<ServerMsg>) {
        join_mode(hub, cred, id, PadKind::Xinput)
    }

    fn packet(flags: u8, buttons: u16) -> [u8; 16] {
        InputPacket { flags, state: PadState { buttons, ..Default::default() }, seq: 0 }.encode()
    }

    fn pin(hub: &Hub) -> String {
        hub.snapshot().pairing.unwrap().pin
    }

    fn occupant(hub: &Hub, slot: usize) -> Option<String> {
        hub.snapshot().slots[slot].device.as_ref().map(|d| d.id.clone())
    }

    #[test]
    fn rejects_without_pairing_or_wrong_token() {
        let (hub, _) = hub();
        assert_eq!(join(&hub, Credential::Token("x".into()), "a").0.unwrap_err(), JoinError::BadCredential);
        hub.start_pairing();
        assert_eq!(join(&hub, Credential::Token("x".into()), "a").0.unwrap_err(), JoinError::BadCredential);
        hub.stop_pairing();
        assert!(hub.snapshot().pairing.is_none());
    }

    #[test]
    fn qr_fills_from_p1_and_code_from_p4() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        let p = pin(&hub);
        assert_eq!(join(&hub, Credential::Pin(p.clone()), "code1").0.unwrap().slot, 4);
        assert_eq!(join(&hub, Credential::Token(token.clone()), "qr1").0.unwrap().slot, 1);
        assert_eq!(join(&hub, Credential::Token(token), "qr2").0.unwrap().slot, 2);
        assert_eq!(join(&hub, Credential::Pin(p), "code2").0.unwrap().slot, 3);
    }

    #[test]
    fn full_room_qr_replaces_latest_code_device() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        let p = pin(&hub);
        join(&hub, Credential::Token(token.clone()), "qr1").0.unwrap();
        join(&hub, Credential::Token(token.clone()), "qr2").0.unwrap();
        let (_, _rx_c1) = join(&hub, Credential::Pin(p.clone()), "code1");
        let (_, mut rx_c2) = join(&hub, Credential::Pin(p.clone()), "code2"); // slot 3

        assert_eq!(join(&hub, Credential::Pin(p), "code3").0.unwrap_err(), JoinError::Full);

        let j = join(&hub, Credential::Token(token.clone()), "qr3").0.unwrap();
        assert_eq!(j.slot, 3);
        assert!(matches!(rx_c2.try_recv(), Ok(ServerMsg::Kicked { .. })));
        assert_eq!(occupant(&hub, 2).as_deref(), Some("qr3"));

        // Só QR na sala, exceto code1: mais um QR tira o code1; o próximo não entra.
        join(&hub, Credential::Token(token.clone()), "qr4").0.unwrap();
        assert_eq!(join(&hub, Credential::Token(token), "qr5").0.unwrap_err(), JoinError::Full);
    }

    #[test]
    fn wrong_pin_attempts_rotate_the_pin() {
        let (hub, _) = hub();
        hub.start_pairing();
        let original = pin(&hub);
        let wrong = if original == "000000" { "111111" } else { "000000" };
        for _ in 0..MAX_PIN_FAILURES {
            assert!(join(&hub, Credential::Pin(wrong.into()), "a").0.is_err());
        }
        assert_ne!(pin(&hub), original);
        assert!(join(&hub, Credential::Pin(original), "a").0.is_err());
    }

    #[test]
    fn resume_returns_to_same_slot_even_after_pairing_ends() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        join(&hub, Credential::Token(token.clone()), "a").0.unwrap();
        let b = join(&hub, Credential::Token(token), "b").0.unwrap();
        assert_eq!(b.slot, 2);
        hub.stop_pairing();
        hub.leave(b.conn_id);
        assert!(occupant(&hub, 1).is_none());

        let again = join(&hub, Credential::Resume(b.resume.clone()), "b").0.unwrap();
        assert_eq!(again.slot, 2);
        // Chave de outro aparelho não serve.
        assert!(join(&hub, Credential::Resume(again.resume), "c").0.is_err());
    }

    #[test]
    fn input_reaches_virtual_pad_and_tracks_source() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let j = join(&hub, Credential::Token(token), "a").0.unwrap();

        let packet = InputPacket {
            flags: FLAG_PHYSICAL_GAMEPAD,
            state: PadState { buttons: buttons::A, rt: 200, lx: -500, ..Default::default() },
            seq: 1,
        };
        assert!(hub.apply_input(j.conn_id, &packet.encode()));
        assert!(!hub.apply_input(j.conn_id, &[0u8; 3]));

        assert_eq!(backend.handles()[0].state(), packet.state);
        let dev = hub.snapshot().slots[0].device.clone().unwrap();
        assert_eq!(dev.source, InputSource::Gamepad);
        assert_eq!(dev.mode, PadKind::Xinput);
        assert!(dev.virtual_pad);
    }

    #[test]
    fn session_input_is_ignored_while_the_stream_drives_the_pad_and_returns_after() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let j = join(&hub, Credential::Token(token), "a").0.unwrap();
        // Sem transmissão: a sessão manda normalmente.
        hub.apply_input(j.conn_id, &packet(0, buttons::A));
        assert_eq!(backend.handles()[0].state().buttons, buttons::A);
        // A transmissão assume: a sessão é ignorada.
        hub.apply_stream_input(j.conn_id, &packet(0, buttons::B));
        hub.apply_input(j.conn_id, &packet(0, 0));
        assert_eq!(backend.handles()[0].state().buttons, buttons::B);
        // Player fechado: depois do prazo, a sessão volta a valer.
        hub.lock().devices.get_mut(&j.conn_id).unwrap().stream_until = Some(Instant::now());
        hub.apply_input(j.conn_id, &packet(0, buttons::X));
        assert_eq!(backend.handles()[0].state().buttons, buttons::X);
    }

    #[test]
    fn neutral_touch_packet_does_not_demote_a_physical_gamepad() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        let j = join(&hub, Credential::Token(token), "a").0.unwrap();
        let source = |hub: &Hub| hub.snapshot().slots[0].device.clone().unwrap().source;

        hub.apply_input(j.conn_id, &packet(FLAG_PHYSICAL_GAMEPAD, buttons::A));
        assert_eq!(source(&hub), InputSource::Gamepad);
        // "Soltar tudo" sem a flag (manete sumiu por um instante): continua física.
        hub.apply_input(j.conn_id, &packet(0, 0));
        assert_eq!(source(&hub), InputSource::Gamepad);
        // Toque de verdade (algum botão apertado, sem a flag) ainda vira "toque".
        hub.apply_input(j.conn_id, &packet(0, buttons::B));
        assert_eq!(source(&hub), InputSource::Touch);
    }

    #[test]
    fn home_button_reaches_virtual_pad() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let j = join(&hub, Credential::Token(token), "a").0.unwrap();
        hub.apply_input(j.conn_id, &packet(0, buttons::HOME));
        assert_eq!(backend.handles()[0].state().buttons, buttons::HOME);
    }

    #[test]
    fn join_in_dinput_creates_ds4_directly() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        join_mode(&hub, Credential::Token(token), "a", PadKind::Dinput).0.unwrap();
        // Nenhum Xbox 360 "fantasma" é criado antes do DS4.
        let pads = backend.handles();
        assert_eq!(pads.len(), 1);
        assert_eq!(pads[0].kind, PadKind::Dinput);
        assert_eq!(hub.snapshot().slots[0].device.as_ref().unwrap().mode, PadKind::Dinput);
    }

    #[test]
    fn mode_flag_recreates_pad_and_tells_phone() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let (j, mut rx) = join(&hub, Credential::Token(token), "a");
        let j = j.unwrap();

        hub.apply_input(j.conn_id, &packet(FLAG_DINPUT, buttons::A));
        let plugged = backend.plugged();
        assert_eq!(plugged.len(), 1, "o Xbox 360 anterior foi desconectado");
        assert_eq!(plugged[0].kind, PadKind::Dinput);
        assert_eq!(plugged[0].state().buttons, buttons::A);
        // O controle antigo foi solto antes de sair.
        assert_eq!(backend.handles()[0].state(), PadState::default());
        assert_eq!(rx.try_recv().unwrap(), ServerMsg::Mode { mode: PadKind::Dinput, pad_error: None });
        assert_eq!(hub.snapshot().slots[0].device.as_ref().unwrap().mode, PadKind::Dinput);
    }

    /// Segurança: um celular alternando o modo a cada pacote não pode criar
    /// e remover controles virtuais sem parar.
    #[test]
    fn mode_switch_is_rate_limited() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let j = join(&hub, Credential::Token(token), "a").0.unwrap();
        for i in 0..100 {
            let flags = if i % 2 == 0 { FLAG_DINPUT } else { 0 };
            hub.apply_input(j.conn_id, &packet(flags, 0));
        }
        // 1 criado no join + 1 troca permitida dentro do intervalo.
        assert_eq!(backend.handles().len(), 2);
        assert_eq!(backend.plugged().len(), 1);
    }

    #[test]
    fn move_keeps_each_device_mode() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        join_mode(&hub, Credential::Token(token.clone()), "x", PadKind::Xinput).0.unwrap();
        join_mode(&hub, Credential::Token(token), "d", PadKind::Dinput).0.unwrap();
        hub.move_to("x", 2).unwrap();
        let snap = hub.snapshot();
        assert_eq!(snap.slots[0].device.as_ref().unwrap().mode, PadKind::Dinput);
        assert_eq!(snap.slots[1].device.as_ref().unwrap().mode, PadKind::Xinput);
        let mut kinds: Vec<_> = backend.plugged().iter().map(|p| p.kind).collect();
        kinds.sort_by_key(|k| *k == PadKind::Dinput);
        assert_eq!(kinds, [PadKind::Xinput, PadKind::Dinput]);
    }

    #[test]
    fn leaving_unplugs_the_virtual_pad() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let j = join(&hub, Credential::Token(token), "a").0.unwrap();
        assert_eq!(backend.plugged().len(), 1);
        hub.leave(j.conn_id);
        assert!(backend.plugged().is_empty());
    }

    #[test]
    fn move_swaps_devices_and_notifies_phones() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        let (_, mut rx_a) = join(&hub, Credential::Token(token.clone()), "a");
        let (_, mut rx_b) = join(&hub, Credential::Token(token), "b");

        hub.move_to("a", 2).unwrap();
        assert_eq!(occupant(&hub, 0).as_deref(), Some("b"));
        assert_eq!(occupant(&hub, 1).as_deref(), Some("a"));
        assert_eq!(rx_a.try_recv().unwrap(), ServerMsg::Slot { slot: 2 });
        assert_eq!(rx_b.try_recv().unwrap(), ServerMsg::Slot { slot: 1 });

        hub.move_to("a", 4).unwrap();
        assert!(occupant(&hub, 1).is_none());
        assert_eq!(occupant(&hub, 3).as_deref(), Some("a"));
        assert!(!hub.snapshot().slots[1].device.is_some());
        assert!(hub.move_to("a", 5).is_err());
    }

    #[test]
    fn disconnect_kicks_and_revokes_resume() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        let (j, mut rx) = join(&hub, Credential::Token(token), "a");
        let j = j.unwrap();
        assert!(hub.disconnect("a"));
        assert!(matches!(rx.try_recv(), Ok(ServerMsg::Kicked { .. })));
        assert!(occupant(&hub, 0).is_none());
        assert!(join(&hub, Credential::Resume(j.resume), "a").0.is_err());
        // A conexão antiga fechando depois não quebra nada.
        hub.leave(j.conn_id);
    }

    #[test]
    fn same_phone_reconnecting_replaces_old_connection() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        let (old, mut rx_old) = join(&hub, Credential::Token(token.clone()), "a");
        let old = old.unwrap();
        join(&hub, Credential::Token(token.clone()), "b").0.unwrap();
        hub.move_to("a", 3).unwrap();
        let _ = rx_old.try_recv();

        let new = join(&hub, Credential::Token(token), "a").0.unwrap();
        assert_eq!(new.slot, 3);
        assert!(matches!(rx_old.try_recv(), Ok(ServerMsg::Kicked { .. })));
        hub.leave(old.conn_id); // não pode derrubar a conexão nova
        assert_eq!(occupant(&hub, 2).as_deref(), Some("a"));
    }

    #[test]
    fn names_and_ids_are_sanitized() {
        assert_eq!(sanitize_name("  "), "Celular");
        assert_eq!(sanitize_name("a\u{0007}b"), "ab");
        assert_eq!(sanitize_name(&"x".repeat(40)).chars().count(), NAME_MAX);
        let (hub, _) = hub();
        let token = hub.start_pairing();
        assert_eq!(join(&hub, Credential::Token(token), "bad id!").0.unwrap_err(), JoinError::BadClientId);
    }
}
