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
//!
//! Repasse para a transmissão (v0.5.4): enquanto este aparelho **assiste** à
//! transmissão de um amigo, os celulares pareados aqui pela página do controle
//! (QR Code ou código) podem ser repassados ao PC que transmite (`set_relay`).
//! Nesse modo o slot fica sem controle virtual local (o jogo roda no outro PC)
//! e cada pacote vai para o `RelaySink`, que a interface envia pelo canal
//! "input" da transmissão. Amigos (Nick#ID) e manetes que chegaram por uma
//! transmissão nunca são repassados: isso evitaria laços e impede que alguém de
//! fora use este PC como ponte para mandar comandos ao PC de um terceiro.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::{rngs::OsRng, Rng, RngCore};
use serde::Serialize;
use tauri::State;
use tokio::sync::mpsc::UnboundedSender;

use crate::gamepad::{BackendKind, PadBackend, PadKind, VirtualPad, XINPUT_FULL_NOTE};
use crate::protocol::{InputPacket, PadState, PACKET_LEN};

pub const MAX_SLOTS: usize = 4;
/// (v0.5.5) Novas consultas da posição XInput antes de concluir que o XInput está cheio
/// (no máximo 5 × 20 ms, e só quando as 4 posições já respondem como ocupadas).
const XINPUT_INDEX_RETRIES: u32 = 5;
const XINPUT_INDEX_RETRY_DELAY: Duration = Duration::from_millis(20);
/// (v0.5.5) Motivo (`reason` em `welcome`/`mode`): o XInput do Windows está cheio e o PC pôs o
/// aparelho em D-Input. O aparelho abre direto em D-Input, sem gravar como preferência.
pub const MODE_REASON_XINPUT_FULL: &str = "xinputFull";
/// (v0.5.5) Motivo: abriu vaga no XInput e o aparelho voltou ao XInput que ele tinha pedido.
pub const MODE_REASON_XINPUT_RESTORED: &str = "xinputRestored";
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
    /// (v0.5.5) `mode` é o modo real do controle virtual do aparelho. `reason` só vem quando o
    /// PC escolheu o modo no lugar do aparelho (veja `MODE_REASON_XINPUT_FULL`); aí o aparelho
    /// abre direto nesse modo, sem gravar como preferência. Versões antigas ignoram os dois.
    #[serde(rename_all = "camelCase")]
    Welcome {
        slot: u8,
        resume: String,
        pad_error: Option<String>,
        mode: PadKind,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Slot { slot: u8 },
    /// Resultado de uma troca de modo (XInput/D-Input). (v0.5.5) Com `reason`, a troca foi
    /// decidida pelo PC e o aparelho deve passar a usar `mode`.
    #[serde(rename_all = "camelCase")]
    Mode {
        mode: PadKind,
        pad_error: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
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
    /// (v0.5.5) Modo real do controle virtual (pode diferir do pedido; veja `reason`).
    pub mode: PadKind,
    /// (v0.5.5) Por que o PC escolheu `mode` no lugar do aparelho (`MODE_REASON_XINPUT_FULL`).
    pub reason: Option<String>,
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
    /// (v0.5.5) O aparelho pediu XInput, mas o XInput do Windows estava cheio: `mode` virou
    /// D-Input por decisão do PC. Volta a `false` quando ele ganha um XInput de novo.
    forced_dinput: bool,
    /// (v0.5.5) Depois do aviso, o aparelho mandou pacotes em D-Input (ele obedece ao aviso).
    /// Só a esses o aviso é repetido quando pedem XInput com o XInput ainda cheio; clientes que
    /// não entendem o aviso (PC amigo, versões antigas) ficam no DS4 sem receber mensagens.
    forced_ack: bool,
}

impl Device {
    /// (v0.5.5) Modo que o aparelho pediu: XInput se o D-Input foi decisão do PC.
    fn requested_mode(&self) -> PadKind {
        if self.forced_dinput {
            PadKind::Xinput
        } else {
            self.mode
        }
    }

    /// (v0.5.5) Acerta o modo do aparelho depois de colocar um controle virtual no slot dele.
    /// `actual`: o tipo que ficou no slot (`None` = sem controle local, aparelho repassado).
    /// Devolve o motivo a avisar ao aparelho, se o PC mudou o modo no lugar dele.
    fn settle_mode(&mut self, requested: PadKind, actual: Option<PadKind>) -> Option<&'static str> {
        if requested == PadKind::Xinput && actual == Some(PadKind::Dinput) {
            self.mode = PadKind::Dinput;
            if !self.forced_dinput {
                self.forced_dinput = true;
                self.forced_ack = false;
            }
            return Some(MODE_REASON_XINPUT_FULL);
        }
        self.mode = requested;
        if std::mem::take(&mut self.forced_dinput) {
            self.forced_ack = false;
            return Some(MODE_REASON_XINPUT_RESTORED);
        }
        None
    }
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
    /// (v0.5.4) Repasse para a transmissão ligado (veja `Hub::set_relay`).
    relaying: bool,
    /// (v0.5.5) Modo Hub no celular: o P1 é do próprio celular Host, e quem entra começa no P2.
    host_slot_reserved: bool,
}

/// (v0.5.5) Recebe o estado de cada controle (slot 1 a 4) a cada pacote aceito, e um estado
/// neutro quando o aparelho sai ou muda de lugar. O Hub do celular usa isso para transformar
/// os botões dos outros jogadores em toques na tela do Host (`pad_touch.rs`).
pub type InputTap = Arc<dyn Fn(u8, PadState) + Send + Sync>;

/// (v0.5.4) Recebe os pacotes repassados: slot (1 a 4) e o pacote de 16 bytes já validado.
pub type RelaySink = Arc<dyn Fn(u8, [u8; PACKET_LEN]) + Send + Sync>;

/// (v0.5.4) Só celulares pareados aqui pela página do controle (QR Code ou código) podem ser
/// repassados. Amigos (Nick#ID) e manetes de quem assiste a este PC ficam de fora.
fn relayable(method: PairMethod) -> bool {
    matches!(method, PairMethod::Qr | PairMethod::Code)
}

/// "Soltar tudo" no modo do aparelho (sem trocar o controle virtual do outro lado de tipo).
fn neutral_packet(mode: PadKind) -> [u8; PACKET_LEN] {
    let flags = if mode == PadKind::Dinput { crate::protocol::FLAG_DINPUT } else { 0 };
    InputPacket { flags, state: PadState::default(), seq: 0 }.encode()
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
    /// (v0.5.5) Aviso sobre o controle virtual do slot (veja `gamepad::XINPUT_FULL_NOTE`).
    pub pad_note: Option<String>,
    /// (v0.5.4) Os comandos deste aparelho vão para a transmissão que este PC assiste.
    pub relayed: bool,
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
    /// (v0.5.5) O P1 está reservado ao celular Host (modo Hub).
    pub host_slot_reserved: bool,
}

type Listener = Box<dyn Fn(HubSnapshot) + Send + Sync>;

pub struct Hub {
    state: Mutex<HubState>,
    backend: Arc<dyn PadBackend>,
    listener: Mutex<Option<Listener>>,
    relay: Mutex<Option<RelaySink>>,
    /// (v0.5.5) Veja `InputTap`.
    tap: Mutex<Option<InputTap>>,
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
                relaying: false,
                host_slot_reserved: false,
            }),
            backend,
            listener: Mutex::new(None),
            relay: Mutex::new(None),
            tap: Mutex::new(None),
        }
    }

    /// (v0.5.5) Define quem observa o estado de cada controle (`InputTap`). `None` desliga.
    pub fn set_input_tap(&self, tap: Option<InputTap>) {
        *self.tap.lock().unwrap_or_else(|p| p.into_inner()) = tap;
    }

    fn tap(&self) -> Option<InputTap> {
        self.tap.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Avisa o `InputTap` que o controle do `slot` (0 a 3) voltou ao neutro.
    fn tap_released(&self, slot: usize) {
        if let Some(tap) = self.tap() {
            tap(slot as u8 + 1, PadState::default());
        }
    }

    /// (v0.5.5) Modo Hub do celular: reserva o P1 ao próprio Host. Vale só para quem entra
    /// depois; quem já está num slot continua onde está (o Host move, se quiser).
    pub fn set_host_slot_reserved(&self, on: bool) {
        self.mutate(|st| st.host_slot_reserved = on);
    }

    fn relay_sink(&self) -> Option<RelaySink> {
        self.relay.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// (v0.5.4) Liga (`Some`) ou desliga (`None`) o repasse dos celulares para a transmissão
    /// que este aparelho está assistindo.
    ///
    /// - Ligado: os slots dos celulares pareados aqui ficam sem controle virtual local (o jogo
    ///   está no outro PC; no Windows, o controle virtual também apareceria de novo na Gamepad
    ///   API do player como uma manete "local", em dobro) e cada pacote vai para `sink`.
    /// - Desligado: um pacote neutro solta tudo do outro lado e os controles virtuais voltam.
    pub fn set_relay(&self, sink: Option<RelaySink>) {
        let on = sink.is_some();
        let old = std::mem::replace(&mut *self.relay.lock().unwrap_or_else(|p| p.into_inner()), sink);
        let released: Vec<(u8, PadKind)> = self.mutate(|st| {
            st.relaying = on;
            let mut released = Vec::new();
            for slot in 0..MAX_SLOTS {
                let Some(conn) = st.slots[slot].conn else { continue };
                let Some(dev) = st.devices.get(&conn) else { continue };
                if !relayable(dev.method) {
                    continue;
                }
                // (v0.5.5) O D-Input forçado vale só para o XInput DESTE PC: repassado, o
                // aparelho volta ao modo que pediu; de volta, a regra do XInput cheio vale de novo.
                let requested = dev.requested_mode();
                let actual = if on {
                    Self::drop_pad(&mut st.slots[slot]);
                    None
                } else {
                    Some(self.ensure_pad(&mut st.slots[slot], requested))
                };
                let Some(dev) = st.devices.get_mut(&conn) else { continue };
                let reason = dev.settle_mode(requested, actual);
                let mode = dev.mode;
                Self::send_mode_reason(st, conn, reason);
                if !on {
                    released.push((slot as u8 + 1, mode));
                }
            }
            released
        });
        if let Some(old) = old.filter(|_| !on) {
            for (slot, mode) in released {
                old(slot, neutral_packet(mode));
            }
        }
    }

    /// Tira o controle virtual do slot (solto antes), mantendo o aparelho no slot.
    fn drop_pad(slot: &mut Slot) {
        if let Some(mut pad) = slot.pad.take() {
            let _ = pad.update(&PadState::default());
        }
        slot.pad_kind = None;
        slot.pad_error = None;
        slot.xinput_index = None;
    }

    /// Controle virtual do slot conforme o repasse: sem controle local se o aparelho é repassado.
    /// (v0.5.5) Devolve o tipo que ficou no slot (`None` = sem controle local).
    fn attach_pad(&self, st: &mut HubState, slot: usize, method: PairMethod, mode: PadKind) -> Option<PadKind> {
        if st.relaying && relayable(method) {
            Self::drop_pad(&mut st.slots[slot]);
            None
        } else {
            Some(self.ensure_pad(&mut st.slots[slot], mode))
        }
    }

    /// (v0.5.5) Avisa o aparelho que o PC mudou o modo dele (`reason`), com o modo atual.
    fn send_mode_reason(st: &HubState, conn: u64, reason: Option<&'static str>) {
        let (Some(reason), Some(dev)) = (reason, st.devices.get(&conn)) else { return };
        let pad_error = st.slots[dev.slot].pad_error.clone();
        let _ = dev.tx.send(ServerMsg::Mode { mode: dev.mode, pad_error, reason: Some(reason.to_owned()) });
    }

    /// Avisa o outro lado que o aparelho repassado no `slot` (0 a 3) saiu ou mudou: solta tudo.
    fn relay_released(&self, slot: Option<(usize, PadKind)>) {
        if let (Some((slot, mode)), Some(sink)) = (slot, self.relay_sink()) {
            sink(slot as u8 + 1, neutral_packet(mode));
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
                    pad_note: d.forced_dinput.then(|| XINPUT_FULL_NOTE.to_owned()),
                    relayed: st.relaying && relayable(d.method),
                }),
            })
            .collect();
        let pairing = st
            .pairing
            .as_ref()
            .filter(|p| p.active())
            .map(|p| PairingView { pin: p.pin.clone(), expires_at: p.expires_at_ms });
        HubSnapshot { slots, pairing, backend: self.backend.kind(), host_slot_reserved: st.host_slot_reserved }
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
    ///
    /// (v0.5.5) Devolve o tipo que ficou no slot (`pad_kind`). Com o XInput do Windows cheio,
    /// um pedido de XInput pode resultar em `Dinput`; quem chama acerta o modo do aparelho
    /// (`Device::settle_mode`) e avisa o aparelho, que passa a mostrar o layout D-Input.
    fn ensure_pad(&self, slot: &mut Slot, kind: PadKind) -> PadKind {
        if slot.pad.is_some() && slot.pad_kind == Some(kind) {
            return kind;
        }
        // (v0.5.5) Já é um DS4 e o XInput continua cheio: um Xbox 360 novo ficaria invisível.
        // O DS4 fica como está, sem desconectar e reconectar (o jogo veria o controle sumir).
        if kind == PadKind::Xinput
            && slot.pad.is_some()
            && slot.pad_kind == Some(PadKind::Dinput)
            && self.backend.xinput_full()
        {
            return PadKind::Dinput;
        }
        if let Some(mut old) = slot.pad.take() {
            let _ = old.update(&PadState::default());
        }
        // `pad_kind` é o tipo real do controle (ou o da última tentativa, se falhou).
        slot.pad_kind = Some(kind);
        // (v0.5.5) Cheio ANTES de criar: o controle novo não tem como ganhar posição. Conferir
        // só depois não basta: com 4 posições ocupadas (o novo entre elas) e um driver antigo
        // que não informa a posição, um controle que o jogo vê viraria DS4 por engano.
        let xinput_was_full = kind == PadKind::Xinput && self.backend.xinput_full();
        match self.backend.create(kind) {
            Ok(mut pad) => {
                let index = self.xinput_index_of(pad.as_mut(), kind, xinput_was_full);
                if xinput_was_full && index.is_none() {
                    // (v0.5.5) O Windows só tem 4 posições XInput. O 5º Xbox 360 (ex.: 4 amigos
                    // + a manete física de quem transmite) existe, mas o jogo não o vê: o
                    // jogador "só assiste". Um DualShock 4 não usa essas posições.
                    if let Ok(ds4) = self.backend.create(PadKind::Dinput) {
                        drop(pad); // desconecta o Xbox 360 invisível
                        slot.pad = Some(ds4);
                        slot.pad_kind = Some(PadKind::Dinput);
                        slot.pad_error = None;
                        slot.xinput_index = None;
                        return PadKind::Dinput;
                    }
                }
                slot.xinput_index = index;
                slot.pad = Some(pad);
                slot.pad_error = None;
            }
            Err(e) => {
                slot.pad_error = Some(e);
                slot.xinput_index = None;
            }
        }
        kind
    }

    /// (v0.5.5) Posição XInput de um controle recém-criado. Só quando ela não vem e o XInput
    /// já estava cheio, pergunta de novo algumas vezes: uma posição pode ter acabado de
    /// liberar (outro controle saindo) e o Windows demora um instante para atribuí-la.
    fn xinput_index_of(&self, pad: &mut dyn VirtualPad, kind: PadKind, was_full: bool) -> Option<u32> {
        let mut index = pad.xinput_index();
        if kind != PadKind::Xinput || !was_full {
            return index;
        }
        for _ in 0..XINPUT_INDEX_RETRIES {
            if index.is_some() {
                break;
            }
            std::thread::sleep(XINPUT_INDEX_RETRY_DELAY);
            index = pad.xinput_index();
        }
        index
    }

    fn release_slot(slot: &mut Slot) {
        slot.conn = None;
        slot.pad = None; // drop desconecta o controle virtual
        slot.pad_kind = None;
        slot.pad_error = None;
        slot.xinput_index = None;
    }

    fn pick_slot(st: &HubState, method: PairMethod, preferred: Option<usize>) -> Option<usize> {
        // (v0.5.5) Modo Hub: o P1 é do celular Host, ninguém que entra ocupa esse lugar.
        let first = usize::from(st.host_slot_reserved);
        if let Some(p) = preferred.filter(|&p| (first..MAX_SLOTS).contains(&p) && st.slots[p].conn.is_none()) {
            return Some(p);
        }
        let mut free = (first..MAX_SLOTS).filter(|&i| st.slots[i].conn.is_none());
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
                    forced_dinput: false,
                    forced_ack: false,
                },
            );
            st.slots[slot].conn = Some(conn);
            let actual = self.attach_pad(st, slot, method, req.mode);
            // (v0.5.5) XInput cheio: o aparelho entra direto em D-Input. O motivo vai no
            // `welcome` (não numa mensagem `mode` depois), para ele já abrir no layout certo.
            let dev = st.devices.get_mut(&conn).expect("aparelho acabou de entrar");
            let reason = dev.settle_mode(req.mode, actual);
            let mode = dev.mode;

            Ok(Joined {
                conn_id: conn,
                slot: slot as u8 + 1,
                resume,
                mode,
                reason: reason.map(str::to_owned),
                pad_error: st.slots[slot].pad_error.clone(),
            })
        })
    }

    /// Chamado quando a conexão fecha. Ignora conexões já substituídas.
    pub fn leave(&self, conn: u64) {
        let present = self.lock().devices.contains_key(&conn);
        if present {
            let (relayed, slot) = self.mutate(|st| {
                let Some(dev) = st.devices.remove(&conn) else { return (None, None) };
                Self::release_slot(&mut st.slots[dev.slot]);
                ((st.relaying && relayable(dev.method)).then_some((dev.slot, dev.mode)), Some(dev.slot))
            });
            self.relay_released(relayed);
            if let Some(slot) = slot {
                self.tap_released(slot);
            }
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
        let mut relay_slot = None;
        let tap_slot: Option<usize>;
        let changed = {
            let mut st = self.lock();
            let relaying = st.relaying;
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
            tap_slot = Some(slot);
            let relayed = relaying && relayable(dev.method);

            // Troca de modo, com limite de frequência. Dentro do intervalo,
            // o pedido fica pendente: o próximo pacote depois dele aplica.
            let now = Instant::now();
            let may_switch = dev.last_mode_switch.map_or(true, |t| now.duration_since(t) >= MODE_SWITCH_COOLDOWN);
            if relayed {
                // (v0.5.4) Repassado: o controle virtual (e a troca de tipo) fica no PC que
                // transmite. Aqui só o modo pedido é guardado e confirmado ao celular.
                if dev.mode != wanted && may_switch {
                    dev.mode = wanted;
                    dev.last_mode_switch = Some(now);
                    let _ = dev.tx.send(ServerMsg::Mode { mode: wanted, pad_error: None, reason: None });
                    changed = true;
                }
                relay_slot = Some(slot);
            } else {
                if dev.forced_dinput && wanted == PadKind::Dinput {
                    // (v0.5.5) O aparelho passou ao D-Input que o PC pediu.
                    dev.forced_ack = true;
                }
                if dev.mode != wanted && may_switch {
                    dev.last_mode_switch = Some(now);
                    if dev.forced_dinput && wanted == PadKind::Xinput && self.backend.xinput_full() {
                        // (v0.5.5) Pediu XInput, mas o XInput continua cheio: fica no DS4. Quem já
                        // obedeceu ao aviso (trocou o layout à mão) recebe o aviso de novo e volta
                        // ao D-Input; quem não entende o aviso não recebe nada (sem repetição).
                        if std::mem::take(&mut dev.forced_ack) {
                            let tx = dev.tx.clone();
                            let pad_error = st.slots[slot].pad_error.clone();
                            let reason = Some(MODE_REASON_XINPUT_FULL.to_owned());
                            let _ = tx.send(ServerMsg::Mode { mode: PadKind::Dinput, pad_error, reason });
                        }
                    } else {
                        let actual = self.ensure_pad(&mut st.slots[slot], wanted);
                        let pad_error = st.slots[slot].pad_error.clone();
                        let Some(dev) = st.devices.get_mut(&conn) else { return true };
                        // Normal: confirma o modo pedido (sem motivo). Com o XInput cheio, o PC
                        // escolhe D-Input e diz o motivo; o aparelho troca o layout sozinho.
                        let reason = dev.settle_mode(wanted, Some(actual)).map(str::to_owned);
                        let _ = dev.tx.send(ServerMsg::Mode { mode: dev.mode, pad_error, reason });
                        changed = true;
                    }
                }
            }

            // Os botões têm o mesmo significado nos dois modos, então o
            // controle atual recebe o estado mesmo com uma troca pendente.
            if let Some(pad) = st.slots[slot].pad.as_mut() {
                let _ = pad.update(&packet.state);
            }
            changed
        };
        if let (Some(slot), Some(sink)) = (relay_slot, self.relay_sink()) {
            // O pacote vai já validado (flags e botões desconhecidos zerados).
            sink(slot as u8 + 1, packet.encode());
        }
        if let (Some(slot), Some(tap)) = (tap_slot, self.tap()) {
            tap(slot as u8 + 1, packet.state);
        }
        if changed {
            self.notify(self.snapshot());
        }
        true
    }

    fn conn_by_client(st: &HubState, client_id: &str) -> Option<u64> {
        st.devices.iter().find(|(_, d)| d.client_id == client_id).map(|(&c, _)| c)
    }

    /// (v0.5.8) Conexão atual do aparelho `client_id`, se ele estiver na sala. A conexão muda
    /// quando o aparelho sai e volta (ou reconecta), mas o `client_id` continua o mesmo.
    pub fn conn_of(&self, client_id: &str) -> Option<u64> {
        Self::conn_by_client(&self.lock(), client_id)
    }

    /// (v0.5.8) `client_id` do aparelho na conexão `conn`, se ela ainda existir.
    pub fn client_of(&self, conn: u64) -> Option<String> {
        self.lock().devices.get(&conn).map(|d| d.client_id.clone())
    }

    pub fn disconnect(&self, client_id: &str) -> bool {
        let (found, relayed) = self.mutate(|st| {
            let Some(conn) = Self::conn_by_client(st, client_id) else {
                return (false, None);
            };
            let relayed_mode =
                st.devices.get(&conn).filter(|d| st.relaying && relayable(d.method)).map(|d| d.mode);
            let slot = Self::kick_locked(st, conn, "Desconectado pelo PC.");
            // Sem retomada: para voltar, precisa parear de novo.
            st.resume.retain(|_, r| r.client_id != client_id);
            (true, slot.zip(relayed_mode))
        });
        self.relay_released(relayed);
        if found {
            // Qualquer slot pode ter sido o do aparelho; soltar os 4 é barato e nunca prende toque.
            (0..MAX_SLOTS).for_each(|s| self.tap_released(s));
        }
        found
    }

    /// Move o aparelho para `target` (1 a 4). Se o slot estiver ocupado, troca.
    pub fn move_to(&self, client_id: &str, target: u8) -> Result<(), String> {
        let to = usize::from(target).checked_sub(1).filter(|&t| t < MAX_SLOTS).ok_or("Slot inválido.")?;
        let moved = self.mutate(|st| -> Result<Vec<(usize, PadKind)>, String> {
            let conn = Self::conn_by_client(st, client_id).ok_or("Controle não encontrado.")?;
            let from = st.devices[&conn].slot;
            if from == to {
                return Ok(Vec::new());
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
                // (v0.5.5) Quem está em D-Input por XInput cheio tenta o XInput de novo.
                let (mode, method) =
                    st.devices.get(&c).map_or((PadKind::Xinput, PairMethod::Friend), |d| (d.requested_mode(), d.method));
                let actual = self.attach_pad(st, slot, method, mode);
                let mut reason = None;
                if let Some(d) = st.devices.get_mut(&c) {
                    d.slot = slot;
                    reason = d.settle_mode(mode, actual);
                    let _ = d.tx.send(ServerMsg::Slot { slot: slot as u8 + 1 });
                    for r in st.resume.values_mut().filter(|r| r.client_id == d.client_id) {
                        r.slot = slot;
                    }
                }
                Self::send_mode_reason(st, c, reason);
            }
            // A posição antiga de cada aparelho repassado fica solta do outro lado (no modo dele,
            // para não trocar o tipo do controle de lá). Posições de quem não é repassado não
            // são tocadas: mandar algo nelas criaria um jogador fantasma no PC que transmite.
            let released = |c: Option<u64>| c.and_then(|c| st.devices.get(&c)).filter(|d| relayable(d.method)).map(|d| d.mode);
            if !st.relaying {
                return Ok(Vec::new());
            }
            Ok([(from, released(Some(conn))), (to, released(other))].into_iter().filter_map(|(s, m)| m.map(|m| (s, m))).collect())
        })?;
        for released in moved {
            self.relay_released(Some(released));
        }
        // (v0.5.5) Os dois slots trocaram de dono: nada do dono antigo continua apertado.
        (0..MAX_SLOTS).for_each(|s| self.tap_released(s));
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn controllers_snapshot(hub: State<'_, Arc<Hub>>) -> HubSnapshot {
    hub.snapshot()
}

/// (v0.5.4) Mesmo nome de `RELAY_EVENT` em src/composables/useRelay.ts.
pub const RELAY_EVENT: &str = "relay-input";

/// (v0.5.4) Pacote de um celular pareado aqui, entregue ao player para ir pela transmissão.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RelayedPad {
    /// 1 a 4: o slot do celular neste aparelho.
    pub slot: u8,
    /// Pacote de 16 bytes de `protocol.rs`, já validado.
    pub packet: Vec<u8>,
}

/// (v0.5.4) O player liga o repasse enquanto está aberto (e desliga ao minimizar ou sair).
#[tauri::command]
pub fn controllers_relay(app: tauri::AppHandle, hub: State<'_, Arc<Hub>>, on: bool) {
    use tauri::Emitter;
    let sink = on.then(|| {
        Arc::new(move |slot: u8, packet: [u8; PACKET_LEN]| {
            let _ = app.emit(RELAY_EVENT, RelayedPad { slot, packet: packet.to_vec() });
        }) as RelaySink
    });
    hub.set_relay(sink);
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

    /// (v0.5.5) REPRODUÇÃO do "o 4º jogador só assiste": o PC que transmite tem uma manete
    /// física (XInput 1), então sobram 3 posições XInput para os 4 slots. O 4º amigo ganhava
    /// um Xbox 360 virtual que nenhum jogo XInput enxerga. Agora ele entra como DS4, com aviso.
    #[test]
    fn fourth_player_becomes_ds4_when_xinput_is_full() {
        let backend = Arc::new(MockBackend::with_xinput_limit(3));
        let hub = Hub::new(backend.clone());
        let mut rxs = Vec::new();
        for id in ["peer-a", "peer-b", "peer-c", "peer-d"] {
            let (j, rx) = join(&hub, Credential::Approved, id);
            j.unwrap();
            rxs.push(rx);
        }
        let snap = hub.snapshot();
        let dev = |i: usize| snap.slots[i].device.clone().unwrap();
        for i in 0..3 {
            assert_eq!(dev(i).xinput_index, Some(i as u32));
            assert_eq!(dev(i).pad_note, None);
        }
        assert_eq!(dev(3).xinput_index, None);
        assert_eq!(dev(3).pad_note.as_deref(), Some(XINPUT_FULL_NOTE));
        assert!(dev(3).virtual_pad);
        // (v0.5.5) O modo do aparelho passa a ser D-Input (é o que o painel e o aparelho mostram).
        assert_eq!(dev(3).mode, PadKind::Dinput);
        let kinds: Vec<_> = backend.plugged().iter().map(|h| h.kind).collect();
        assert_eq!(kinds, [PadKind::Xinput, PadKind::Xinput, PadKind::Xinput, PadKind::Dinput]);
        // O 4º jogador controla o DS4, mesmo mandando pacotes XInput (cliente antigo, PC amigo):
        // o DS4 não é recriado e nenhum aviso é repetido para quem não entende o aviso.
        let conn = hub.lock().slots[3].conn.unwrap();
        assert!(hub.apply_input(conn, &packet(0, buttons::A)));
        assert_eq!(backend.plugged()[3].state().buttons, buttons::A);
        assert_eq!(backend.handles().len(), 5, "só o Xbox invisível e o DS4 foram criados para o 4º");
        assert!(rxs[3].try_recv().is_err());
    }

    /// (v0.5.5) O aparelho que caiu no D-Input já recebe isso no `welcome`, para abrir direto no
    /// layout D-Input. Os outros entram como sempre (XInput, sem motivo).
    #[test]
    fn welcome_tells_the_fourth_player_to_open_in_dinput() {
        let backend = Arc::new(MockBackend::with_xinput_limit(3));
        let hub = Hub::new(backend);
        let joined: Vec<_> = ["a", "b", "c", "d"].iter().map(|id| join(&hub, Credential::Approved, id)).collect();
        for (j, _) in &joined[..3] {
            let j = j.as_ref().unwrap();
            assert_eq!((j.mode, j.reason.as_deref()), (PadKind::Xinput, None));
        }
        let d = joined[3].0.as_ref().unwrap();
        assert_eq!((d.mode, d.reason.as_deref()), (PadKind::Dinput, Some(MODE_REASON_XINPUT_FULL)));
        let json = serde_json::to_string(&ServerMsg::Welcome {
            slot: d.slot,
            resume: d.resume.clone(),
            pad_error: None,
            mode: d.mode,
            reason: d.reason.clone(),
        })
        .unwrap();
        assert!(json.contains(r#""mode":"dinput""#) && json.contains(r#""reason":"xinputFull""#), "{json}");
        // Sem motivo, o campo nem aparece (versões antigas veem o welcome de sempre + `mode`).
        let plain = serde_json::to_string(&ServerMsg::Mode { mode: PadKind::Xinput, pad_error: None, reason: None }).unwrap();
        assert!(!plain.contains("reason"), "{plain}");
    }

    /// (v0.5.5) Quem obedeceu ao aviso e troca à mão para XInput com o XInput ainda cheio volta ao
    /// D-Input (o aviso é repetido); quando abre vaga, o pedido de XInput é atendido.
    #[test]
    fn asking_for_xinput_while_full_keeps_ds4_and_restores_when_free() {
        let backend = Arc::new(MockBackend::with_xinput_limit(3));
        let hub = Hub::new(backend.clone());
        let mut joined: Vec<_> = ["a", "b", "c", "d"].iter().map(|id| join(&hub, Credential::Approved, id)).collect();
        let conn = joined[3].0.as_ref().unwrap().conn_id;
        let rx = &mut joined[3].1;
        // Abriu em D-Input (obedeceu).
        assert!(hub.apply_input(conn, &packet(FLAG_DINPUT, 0)));
        // Trocou à mão para XInput: continua DS4 e recebe o aviso de novo.
        hub.lock().devices.get_mut(&conn).unwrap().last_mode_switch = None;
        assert!(hub.apply_input(conn, &packet(0, buttons::A)));
        assert_eq!(
            rx.try_recv().unwrap(),
            ServerMsg::Mode { mode: PadKind::Dinput, pad_error: None, reason: Some(MODE_REASON_XINPUT_FULL.into()) }
        );
        assert_eq!(backend.plugged().last().unwrap().kind, PadKind::Dinput);
        assert_eq!(backend.plugged().last().unwrap().state().buttons, buttons::A);
        // Um jogador sai: abre vaga. O próximo pedido de XInput é atendido e avisado.
        drop(joined.remove(0));
        assert!(hub.disconnect("a"));
        hub.lock().devices.get_mut(&conn).unwrap().last_mode_switch = None;
        assert!(hub.apply_input(conn, &packet(0, 0)));
        let rx = &mut joined[2].1;
        assert_eq!(
            rx.try_recv().unwrap(),
            ServerMsg::Mode { mode: PadKind::Xinput, pad_error: None, reason: Some(MODE_REASON_XINPUT_RESTORED.into()) }
        );
        let d = hub.snapshot().slots[3].device.clone().unwrap();
        assert_eq!((d.mode, d.pad_note), (PadKind::Xinput, None));
        assert!(d.xinput_index.is_some());
    }

    /// (v0.5.5) Sem o XInput cheio nada muda: 4 Xbox 360, todos com posição, sem aviso.
    #[test]
    fn four_players_stay_xinput_when_there_is_room() {
        let backend = Arc::new(MockBackend::with_xinput_limit(4));
        let hub = Hub::new(backend.clone());
        let _rxs: Vec<_> = ["a", "b", "c", "d"].iter().map(|id| join(&hub, Credential::Approved, id).1).collect();
        assert!(backend.plugged().iter().all(|h| h.kind == PadKind::Xinput));
        assert!(hub.snapshot().slots.iter().all(|s| s.device.as_ref().unwrap().pad_note.is_none()));
    }

    /// (v0.5.5) Driver antigo que não informa a posição XInput: com 4 posições no total e 4
    /// jogadores, todos são vistos pelo jogo e nenhum pode virar DS4. A decisão usa o XInput
    /// cheio ANTES de criar o controle, não a posição que o driver deixou de informar.
    #[test]
    fn old_driver_without_index_never_demotes_a_visible_pad() {
        let backend =
            Arc::new(MockBackend { xinput_limit: Some(4), hide_xinput_index: true, ..Default::default() });
        let hub = Hub::new(backend.clone());
        let _rxs: Vec<_> = ["a", "b", "c", "d"].iter().map(|id| join(&hub, Credential::Approved, id).1).collect();
        assert!(backend.plugged().iter().all(|h| h.kind == PadKind::Xinput));
        assert!(hub.snapshot().slots.iter().all(|s| s.device.as_ref().unwrap().pad_note.is_none()));
    }

    /// (v0.5.5) Quem entrou como DS4 tenta o XInput de novo ao mudar de slot, se houver vaga.
    #[test]
    fn ds4_fallback_retries_xinput_after_a_slot_frees_up() {
        let backend = Arc::new(MockBackend::with_xinput_limit(3));
        let hub = Hub::new(backend.clone());
        let _rxs: Vec<_> = ["a", "b", "c", "d"].iter().map(|id| join(&hub, Credential::Approved, id).1).collect();
        assert!(hub.disconnect("a"));
        hub.move_to("d", 1).unwrap();
        let d = hub.snapshot().slots[0].device.clone().unwrap();
        assert_eq!(d.id, "d");
        assert_eq!(d.pad_note, None);
        assert_eq!(d.mode, PadKind::Xinput, "(v0.5.5) voltou ao XInput que tinha pedido");
        assert!(d.xinput_index.is_some());
    }

    /// (v0.5.5) Com o repasse ligado, o D-Input forçado some (o XInput daqui não importa); ao
    /// desligar, a regra do XInput cheio vale de novo e o aparelho volta ao D-Input.
    #[test]
    fn relay_clears_and_restores_the_forced_dinput() {
        let backend = Arc::new(MockBackend::with_xinput_limit(3));
        let hub = Hub::new(backend.clone());
        let token = hub.start_pairing();
        let mut rxs: Vec<_> = ["a", "b", "c"].iter().map(|id| join(&hub, Credential::Approved, id).1).collect();
        let (j, rx) = join(&hub, Credential::Token(token), "phone");
        assert_eq!(j.unwrap().mode, PadKind::Dinput);
        rxs.push(rx);
        let sink: RelaySink = Arc::new(|_, _| {});
        hub.set_relay(Some(sink));
        let phone = || hub.snapshot().slots[3].device.clone().unwrap();
        assert_eq!((phone().mode, phone().pad_note), (PadKind::Xinput, None));
        let restored = ServerMsg::Mode { mode: PadKind::Xinput, pad_error: None, reason: Some(MODE_REASON_XINPUT_RESTORED.into()) };
        assert_eq!(rxs[3].try_recv().unwrap(), restored);
        hub.set_relay(None);
        assert_eq!(phone().mode, PadKind::Dinput);
        assert!(phone().pad_note.is_some());
        let full = ServerMsg::Mode { mode: PadKind::Dinput, pad_error: None, reason: Some(MODE_REASON_XINPUT_FULL.into()) };
        assert_eq!(rxs[3].try_recv().unwrap(), full);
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
        assert_eq!(rx.try_recv().unwrap(), ServerMsg::Mode { mode: PadKind::Dinput, pad_error: None, reason: None });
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

    type Relayed = Arc<std::sync::Mutex<Vec<(u8, [u8; PACKET_LEN])>>>;

    fn sink() -> (RelaySink, Relayed) {
        let got: Relayed = Default::default();
        let g = got.clone();
        (Arc::new(move |slot, p| g.lock().unwrap().push((slot, p))), got)
    }

    fn join_friend(hub: &Hub, id: &str) -> Joined {
        let (tx, _rx) = unbounded_channel();
        hub.join(
            JoinRequest { credential: Credential::Approved, client_id: id.into(), name: id.into(), mode: PadKind::Xinput, link: LinkKind::Lan },
            tx,
        )
        .unwrap()
    }

    /// (v0.5.4) REGRESSÃO do celular pela web ligado a um aparelho que assiste: os comandos dele
    /// vão para a transmissão. Segurança: só celulares pareados aqui (QR/código) são repassados;
    /// um amigo (Nick#ID) ou a manete de quem assiste a este PC nunca vira ponte para outro PC.
    #[test]
    fn relay_forwards_only_locally_paired_phones_and_frees_their_virtual_pads() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let phone = join(&hub, Credential::Token(token), "phone").0.unwrap();
        let friend = join_friend(&hub, "stream-abc-0");
        assert_eq!(backend.plugged().len(), 2);

        let (s, got) = sink();
        hub.set_relay(Some(s));
        // O celular fica sem controle virtual aqui (o jogo está no outro PC); o amigo continua.
        assert_eq!(backend.plugged().len(), 1);
        let snap = hub.snapshot();
        let dev = |i: usize| snap.slots[i].device.clone().unwrap();
        assert!(dev(0).relayed && !dev(0).virtual_pad);
        assert!(!dev(1).relayed && dev(1).virtual_pad);

        hub.apply_input(phone.conn_id, &packet(0, buttons::A));
        hub.apply_input(friend.conn_id, &packet(0, buttons::B));
        let sent = got.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "só o celular é repassado");
        assert_eq!(sent[0].0, 1);
        assert_eq!(InputPacket::decode(&sent[0].1).unwrap().state.buttons, buttons::A);
        assert_eq!(backend.plugged()[0].state().buttons, buttons::B, "o amigo segue no controle local");

        // Desligou (player fechado ou minimizado): solta tudo do outro lado e o controle volta.
        hub.set_relay(None);
        let sent = got.lock().unwrap().clone();
        assert_eq!(sent.len(), 2);
        assert_eq!((sent[1].0, InputPacket::decode(&sent[1].1).unwrap().state), (1, PadState::default()));
        assert_eq!(backend.plugged().len(), 2);
        hub.apply_input(phone.conn_id, &packet(0, buttons::X));
        assert_eq!(got.lock().unwrap().len(), 2, "sem repasse, nada sai");
        assert!(!hub.snapshot().slots[0].device.clone().unwrap().relayed);
    }

    #[test]
    fn relayed_packets_are_sanitized_and_leaving_releases_the_remote_slot() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let (s, got) = sink();
        hub.set_relay(Some(s));
        // Entrou com o repasse já ligado: nenhum controle virtual local.
        let phone = join(&hub, Credential::Token(token), "phone").0.unwrap();
        assert!(backend.plugged().is_empty());

        let mut raw = packet(0xFF, buttons::A | 0x0800);
        raw[0] = 1;
        hub.apply_input(phone.conn_id, &raw);
        let forwarded = InputPacket::decode(&got.lock().unwrap()[0].1).unwrap();
        assert_eq!(forwarded.flags, FLAG_PHYSICAL_GAMEPAD | FLAG_DINPUT, "flags desconhecidas zeradas");
        assert_eq!(forwarded.state.buttons, buttons::A, "bit sem uso descartado");
        // Pacote fora do formato não é repassado.
        assert!(!hub.apply_input(phone.conn_id, &[1u8; 15]));
        assert_eq!(got.lock().unwrap().len(), 1);

        hub.leave(phone.conn_id);
        let last = *got.lock().unwrap().last().unwrap();
        assert_eq!((last.0, InputPacket::decode(&last.1).unwrap().state), (1, PadState::default()));
    }

    /// Mover jogadores com o repasse ligado solta só a posição antiga de quem é repassado, no
    /// modo dele. Mover um amigo não manda nada (criaria um jogador fantasma do outro lado).
    #[test]
    fn moving_with_relay_releases_only_relayed_positions_in_their_mode() {
        let (hub, _) = hub();
        let token = hub.start_pairing();
        join_mode(&hub, Credential::Token(token), "phone", PadKind::Dinput).0.unwrap(); // P1
        join_friend(&hub, "friend"); // P2
        let (s, got) = sink();
        hub.set_relay(Some(s));
        hub.move_to("friend", 3).unwrap();
        assert!(got.lock().unwrap().is_empty(), "amigo não é repassado");
        hub.move_to("phone", 4).unwrap();
        let sent = got.lock().unwrap().clone();
        assert_eq!(sent.len(), 1);
        let p = InputPacket::decode(&sent[0].1).unwrap();
        assert_eq!((sent[0].0, p.state), (1, PadState::default()), "a posição antiga (P1) fica solta");
        assert!(p.is_dinput(), "sem trocar o tipo do controle do outro lado");
    }

    /// Trocar XInput/D-Input com o repasse ligado não cria controles virtuais aqui, mas o modo
    /// fica guardado e vale quando o repasse desliga.
    #[test]
    fn relayed_mode_switch_creates_no_local_pad_until_relay_ends() {
        let (hub, backend) = hub();
        let token = hub.start_pairing();
        let (j, mut rx) = join(&hub, Credential::Token(token), "phone");
        let j = j.unwrap();
        let (s, _got) = sink();
        hub.set_relay(Some(s));
        let created = backend.handles().len();
        hub.apply_input(j.conn_id, &packet(FLAG_DINPUT, 0));
        assert_eq!(backend.handles().len(), created);
        assert_eq!(rx.try_recv().unwrap(), ServerMsg::Mode { mode: PadKind::Dinput, pad_error: None, reason: None });
        hub.set_relay(None);
        assert_eq!(backend.plugged()[0].kind, PadKind::Dinput);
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
