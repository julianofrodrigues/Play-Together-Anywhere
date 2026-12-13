//! Abstração de controle virtual.
//!
//! - Windows: controles virtuais via driver ViGEmBus (`vigem-client`).
//!   - Modo XInput: Xbox 360 com fio.
//!   - Modo D-Input: DualShock 4 com fio (controle PlayStation, HID/DirectInput).
//! - Linux/macOS: backend simulado (`MockBackend`), só para desenvolvimento.
//!   Ele guarda o último estado recebido e não cria nenhum dispositivo real.
//!
//! O estado interno é sempre um `PadState` no layout do XInput. A conversão
//! para o relatório do DualShock 4 (`to_ds4`) não depende de plataforma, para
//! poder ser testada em qualquer sistema.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::protocol::{buttons as xb, PadState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BackendKind {
    Vigem,
    #[cfg_attr(all(windows, not(test)), allow(dead_code))]
    Mock,
}

/// Tipo de controle virtual que o sistema enxerga.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PadKind {
    /// Xbox 360 (XInput).
    #[default]
    Xinput,
    /// DualShock 4 (DirectInput/HID).
    Dinput,
}

impl PadKind {
    /// Valor do parâmetro `mode` da URL do WebSocket.
    pub fn from_query(value: &str) -> Option<Self> {
        match value {
            "xinput" => Some(PadKind::Xinput),
            "dinput" => Some(PadKind::Dinput),
            _ => None,
        }
    }
}

/// Um controle virtual conectado ao sistema. Ao ser descartado (`drop`),
/// o controle é desconectado do sistema.
pub trait VirtualPad: Send {
    fn update(&mut self, state: &PadState) -> Result<(), String>;
    /// Índice do XInput (0 a 3) que o Windows atribuiu, se houver.
    fn xinput_index(&mut self) -> Option<u32>;
}

pub trait PadBackend: Send + Sync {
    fn kind(&self) -> BackendKind;
    fn create(&self, kind: PadKind) -> Result<Box<dyn VirtualPad>, String>;
    /// (v0.5.5) `true` quando as 4 posições do XInput do Windows (`XUSER_MAX_COUNT`) estão
    /// ocupadas, contando manetes físicas, controles virtuais deste app e de outros programas.
    /// Um Xbox 360 virtual criado nesse estado existe, mas jogos XInput não o enxergam.
    fn xinput_full(&self) -> bool {
        false
    }
}

/// (v0.5.5) Aviso mostrado no slot que entrou como DualShock 4 porque o XInput estava cheio.
pub const XINPUT_FULL_NOTE: &str = "O Windows só aceita 4 controles XInput e todos já estão em uso (manetes do PC contam). Este jogador entrou como DualShock 4 (D-Input). Jogos que só leem XInput não o enxergam; Steam e jogos com suporte a PlayStation, sim.";

/// Backend padrão para o sistema atual.
pub fn default_backend() -> Arc<dyn PadBackend> {
    #[cfg(windows)]
    {
        Arc::new(vigem::VigemBackend::default())
    }
    #[cfg(not(windows))]
    {
        Arc::new(MockBackend::default())
    }
}

// ---------------------------------------------------------------------------
// Conversão XInput -> DualShock 4
// ---------------------------------------------------------------------------

/// Bits do relatório do DualShock 4 (mesmos valores do `DS4_BUTTONS` do ViGEm).
pub mod ds4 {
    pub const SQUARE: u16 = 1 << 4;
    pub const CROSS: u16 = 1 << 5;
    pub const CIRCLE: u16 = 1 << 6;
    pub const TRIANGLE: u16 = 1 << 7;
    pub const L1: u16 = 1 << 8;
    pub const R1: u16 = 1 << 9;
    pub const L2: u16 = 1 << 10;
    pub const R2: u16 = 1 << 11;
    pub const SHARE: u16 = 1 << 12;
    pub const OPTIONS: u16 = 1 << 13;
    pub const L3: u16 = 1 << 14;
    pub const R3: u16 = 1 << 15;
    /// Valor do D-pad (4 bits baixos) quando nenhuma direção está apertada.
    pub const HAT_NONE: u16 = 8;
    /// Campo `special`: botão PS.
    pub const SPECIAL_PS: u8 = 1;
}

/// Relatório de entrada do DualShock 4 (mesmo layout do `DS4Report` do ViGEm).
/// Eixos: 0 a 255, centro 128; no eixo Y, 0 = para cima.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ds4Report {
    pub lx: u8,
    pub ly: u8,
    pub rx: u8,
    pub ry: u8,
    pub buttons: u16,
    pub special: u8,
    pub l2: u8,
    pub r2: u8,
}

/// i16 (XInput) -> u8 (DS4), com -32768 = 0, 0 = 128 e 32767 = 255.
fn axis_u8(v: i32) -> u8 {
    ((v + 32768) >> 8).clamp(0, 255) as u8
}

/// D-pad do XInput (4 bits) -> chapéu de 8 direções do DS4 (0 = norte, sentido horário).
fn hat(b: u16) -> u16 {
    let up = b & xb::DPAD_UP != 0;
    let down = b & xb::DPAD_DOWN != 0;
    let left = b & xb::DPAD_LEFT != 0;
    let right = b & xb::DPAD_RIGHT != 0;
    // Direções opostas ao mesmo tempo se anulam, como num D-pad físico.
    let v = if up == down { 0 } else if up { 1 } else { -1 };
    let h = if left == right { 0 } else if right { 1 } else { -1 };
    match (v, h) {
        (1, 0) => 0,
        (1, 1) => 1,
        (0, 1) => 2,
        (-1, 1) => 3,
        (-1, 0) => 4,
        (-1, -1) => 5,
        (0, -1) => 6,
        (1, -1) => 7,
        _ => ds4::HAT_NONE,
    }
}

pub fn to_ds4(s: &PadState) -> Ds4Report {
    const MAP: [(u16, u16); 10] = [
        (xb::A, ds4::CROSS),
        (xb::B, ds4::CIRCLE),
        (xb::X, ds4::SQUARE),
        (xb::Y, ds4::TRIANGLE),
        (xb::LB, ds4::L1),
        (xb::RB, ds4::R1),
        (xb::SELECT, ds4::SHARE),
        (xb::START, ds4::OPTIONS),
        (xb::LS, ds4::L3),
        (xb::RS, ds4::R3),
    ];
    let mut buttons = hat(s.buttons);
    for (from, to) in MAP {
        if s.buttons & from != 0 {
            buttons |= to;
        }
    }
    // No DS4 os gatilhos também têm um bit digital.
    if s.lt > 0 {
        buttons |= ds4::L2;
    }
    if s.rt > 0 {
        buttons |= ds4::R2;
    }
    Ds4Report {
        lx: axis_u8(s.lx.into()),
        ly: axis_u8(-i32::from(s.ly)),
        rx: axis_u8(s.rx.into()),
        ry: axis_u8(-i32::from(s.ry)),
        buttons,
        special: if s.buttons & xb::HOME != 0 { ds4::SPECIAL_PS } else { 0 },
        l2: s.lt,
        r2: s.rt,
    }
}

// ---------------------------------------------------------------------------
// Mock
// ---------------------------------------------------------------------------

/// Registro de um controle simulado, visível para os testes.
#[derive(Clone)]
#[cfg_attr(all(windows, not(test)), allow(dead_code))]
pub struct MockPadHandle {
    pub kind: PadKind,
    pub state: Arc<Mutex<PadState>>,
    /// Passa a `false` quando o controle é desconectado (drop).
    pub plugged: Arc<AtomicBool>,
    /// Quantas vezes o estado foi enviado ao controle.
    pub updates: Arc<AtomicUsize>,
    /// (v0.5.5) Posição XInput simulada (só com `MockBackend::xinput_limit`).
    pub xinput_index: Option<u32>,
    /// (v0.5.5) Não informa a posição ao hub (veja `MockBackend::hide_xinput_index`).
    pub hide_index: bool,
}

#[cfg_attr(all(windows, not(test)), allow(dead_code))]
impl MockPadHandle {
    pub fn state(&self) -> PadState {
        *self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn is_plugged(&self) -> bool {
        self.plugged.load(Ordering::SeqCst)
    }

    pub fn update_count(&self) -> usize {
        self.updates.load(Ordering::SeqCst)
    }
}

/// Backend simulado. Cada controle criado fica registrado em `pads`, na ordem
/// de criação, o que permite testar o fluxo inteiro sem driver.
/// No Windows ele só é usado pelos testes.
#[derive(Default)]
#[cfg_attr(all(windows, not(test)), allow(dead_code))]
pub struct MockBackend {
    pub pads: Arc<Mutex<Vec<MockPadHandle>>>,
    /// (v0.5.5) Simula o limite do XInput do Windows: com `Some(n)`, cada Xbox 360 criado
    /// recebe a menor posição livre abaixo de `n` (ou nenhuma, se todas estão ocupadas).
    /// `Some(3)` simula um PC com uma manete física. `None` (padrão) mantém o comportamento
    /// antigo: nenhuma posição e XInput nunca cheio.
    pub xinput_limit: Option<usize>,
    /// (v0.5.5) Simula um ViGEmBus antigo, que não informa a posição XInput do controle
    /// (`xinput_index` sempre `None`), embora a posição exista e conte como ocupada.
    pub hide_xinput_index: bool,
}

#[cfg_attr(all(windows, not(test)), allow(dead_code))]
impl MockBackend {
    pub fn with_xinput_limit(limit: usize) -> Self {
        Self { xinput_limit: Some(limit), ..Default::default() }
    }

    /// Posições XInput em uso pelos controles simulados ainda plugados.
    fn used_xinput(&self) -> Vec<u32> {
        self.plugged().iter().filter_map(|h| h.xinput_index).collect()
    }

    pub fn handles(&self) -> Vec<MockPadHandle> {
        self.pads.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn plugged(&self) -> Vec<MockPadHandle> {
        self.handles().into_iter().filter(MockPadHandle::is_plugged).collect()
    }
}

#[cfg_attr(all(windows, not(test)), allow(dead_code))]
struct MockPad(MockPadHandle);

impl PadBackend for MockBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Mock
    }

    fn create(&self, kind: PadKind) -> Result<Box<dyn VirtualPad>, String> {
        let xinput_index = match (kind, self.xinput_limit) {
            (PadKind::Xinput, Some(limit)) => {
                let used = self.used_xinput();
                (0..limit as u32).find(|i| !used.contains(i))
            }
            _ => None,
        };
        let handle = MockPadHandle {
            kind,
            state: Arc::new(Mutex::new(PadState::default())),
            plugged: Arc::new(AtomicBool::new(true)),
            updates: Arc::new(AtomicUsize::new(0)),
            xinput_index,
            hide_index: self.hide_xinput_index,
        };
        self.pads.lock().unwrap_or_else(|p| p.into_inner()).push(handle.clone());
        Ok(Box::new(MockPad(handle)))
    }

    fn xinput_full(&self) -> bool {
        self.xinput_limit.is_some_and(|limit| self.used_xinput().len() >= limit)
    }
}

impl VirtualPad for MockPad {
    fn update(&mut self, state: &PadState) -> Result<(), String> {
        *self.0.state.lock().unwrap_or_else(|p| p.into_inner()) = *state;
        self.0.updates.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn xinput_index(&mut self) -> Option<u32> {
        self.0.xinput_index.filter(|_| !self.0.hide_index)
    }
}

impl Drop for MockPad {
    fn drop(&mut self) {
        self.0.plugged.store(false, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// ViGEmBus (Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod vigem {
    use super::*;
    use vigem_client::{Client, DS4Report, DualShock4Wired, TargetId, XButtons, XGamepad, Xbox360Wired};

    const DRIVER_MISSING: &str =
        "Driver ViGEmBus não encontrado. Instale-o para que os jogos vejam os controles.";

    /// Conecta ao driver na primeira criação de controle e reaproveita a
    /// conexão. Se o driver não estiver instalado, tenta de novo na próxima
    /// vez (o usuário pode instalá-lo com o app aberto).
    #[derive(Default)]
    pub struct VigemBackend {
        client: Mutex<Option<Arc<Client>>>,
    }

    impl VigemBackend {
        fn client(&self) -> Result<Arc<Client>, String> {
            let mut guard = self.client.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(c) = guard.as_ref() {
                return Ok(c.clone());
            }
            let client = Arc::new(Client::connect().map_err(|e| match e {
                vigem_client::Error::BusNotFound => DRIVER_MISSING.to_owned(),
                other => format!("Falha ao conectar ao ViGEmBus: {other}"),
            })?);
            *guard = Some(client.clone());
            Ok(client)
        }
    }

    struct XboxPad(Xbox360Wired<Arc<Client>>);
    struct Ds4Pad(DualShock4Wired<Arc<Client>>);

    // SAFETY: os alvos do ViGEm guardam HANDLEs do Windows (dispositivo e
    // evento), que podem ser usados de qualquer thread. Todo acesso a um
    // controle passa pelo mutex do `Hub`, então nunca há uso concorrente.
    unsafe impl Send for XboxPad {}
    unsafe impl Send for Ds4Pad {}

    fn ready<E: std::fmt::Display>(plug: Result<(), E>, wait: impl FnOnce() -> Result<(), E>) -> Result<(), String> {
        plug.map_err(|e| format!("Falha ao criar controle virtual: {e}"))?;
        wait().map_err(|e| format!("Controle virtual não ficou pronto: {e}"))
    }

    impl PadBackend for VigemBackend {
        fn kind(&self) -> BackendKind {
            BackendKind::Vigem
        }

        /// (v0.5.5) Pergunta ao próprio XInput: as 4 posições respondem como conectadas?
        /// Conta tudo o que o jogo vê (manetes físicas, ViGEm, Steam), não só os deste app.
        fn xinput_full(&self) -> bool {
            use windows::Win32::Foundation::ERROR_SUCCESS;
            use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE, XUSER_MAX_COUNT};
            (0..XUSER_MAX_COUNT).all(|i| {
                let mut state = XINPUT_STATE::default();
                // SAFETY: `state` é um XINPUT_STATE válido e vivo durante a chamada.
                unsafe { XInputGetState(i, &mut state) == ERROR_SUCCESS.0 }
            })
        }

        fn create(&self, kind: PadKind) -> Result<Box<dyn VirtualPad>, String> {
            let client = self.client()?;
            match kind {
                PadKind::Xinput => {
                    let mut t = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                    let plug = t.plugin();
                    ready(plug, || t.wait_ready())?;
                    Ok(Box::new(XboxPad(t)))
                }
                PadKind::Dinput => {
                    let mut t = DualShock4Wired::new(client, TargetId::DUALSHOCK4_WIRED);
                    let plug = t.plugin();
                    ready(plug, || t.wait_ready())?;
                    Ok(Box::new(Ds4Pad(t)))
                }
            }
        }
    }

    impl VirtualPad for XboxPad {
        fn update(&mut self, s: &PadState) -> Result<(), String> {
            let report = XGamepad {
                buttons: XButtons { raw: s.buttons },
                left_trigger: s.lt,
                right_trigger: s.rt,
                thumb_lx: s.lx,
                thumb_ly: s.ly,
                thumb_rx: s.rx,
                thumb_ry: s.ry,
            };
            self.0.update(&report).map_err(|e| e.to_string())
        }

        fn xinput_index(&mut self) -> Option<u32> {
            self.0.get_user_index().ok()
        }
    }

    impl VirtualPad for Ds4Pad {
        fn update(&mut self, s: &PadState) -> Result<(), String> {
            let r = to_ds4(s);
            let report = DS4Report {
                thumb_lx: r.lx,
                thumb_ly: r.ly,
                thumb_rx: r.rx,
                thumb_ry: r.ry,
                buttons: r.buttons,
                special: r.special,
                trigger_l: r.l2,
                trigger_r: r.r2,
            };
            self.0.update(&report).map_err(|e| e.to_string())
        }

        fn xinput_index(&mut self) -> Option<u32> {
            None
        }
    }

    // Solta tudo antes de desconectar, para o jogo não ficar com um botão "preso".
    impl Drop for XboxPad {
        fn drop(&mut self) {
            let _ = self.0.update(&XGamepad::default());
            let _ = self.0.unplug();
        }
    }

    impl Drop for Ds4Pad {
        fn drop(&mut self) {
            let _ = self.0.update(&DS4Report::default());
            let _ = self.0.unplug();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: u16) -> PadState {
        PadState { buttons, ..Default::default() }
    }

    #[test]
    fn ds4_neutral_state() {
        let r = to_ds4(&PadState::default());
        assert_eq!(r.buttons, ds4::HAT_NONE);
        assert_eq!((r.lx, r.ly, r.rx, r.ry), (128, 128, 128, 128));
        assert_eq!((r.l2, r.r2, r.special), (0, 0, 0));
    }

    #[test]
    fn ds4_face_shoulder_and_menu_buttons() {
        let cases = [
            (xb::A, ds4::CROSS),
            (xb::B, ds4::CIRCLE),
            (xb::X, ds4::SQUARE),
            (xb::Y, ds4::TRIANGLE),
            (xb::LB, ds4::L1),
            (xb::RB, ds4::R1),
            (xb::SELECT, ds4::SHARE),
            (xb::START, ds4::OPTIONS),
            (xb::LS, ds4::L3),
            (xb::RS, ds4::R3),
        ];
        for (from, to) in cases {
            assert_eq!(to_ds4(&pad(from)).buttons, to | ds4::HAT_NONE, "{from:#06x}");
        }
    }

    #[test]
    fn ds4_home_is_ps_button() {
        let r = to_ds4(&pad(xb::HOME));
        assert_eq!(r.special, ds4::SPECIAL_PS);
        assert_eq!(r.buttons, ds4::HAT_NONE);
    }

    #[test]
    fn ds4_dpad_eight_directions() {
        use xb::{DPAD_DOWN as D, DPAD_LEFT as L, DPAD_RIGHT as R, DPAD_UP as U};
        let cases = [(U, 0), (U | R, 1), (R, 2), (D | R, 3), (D, 4), (D | L, 5), (L, 6), (U | L, 7)];
        for (dirs, expected) in cases {
            assert_eq!(to_ds4(&pad(dirs)).buttons & 0xF, expected, "{dirs:#06x}");
        }
        // Opostas se anulam.
        assert_eq!(to_ds4(&pad(U | D)).buttons & 0xF, ds4::HAT_NONE);
        assert_eq!(to_ds4(&pad(U | D | R)).buttons & 0xF, 2);
    }

    #[test]
    fn ds4_axes_and_triggers() {
        let s = PadState { lx: -32768, ly: 32767, rx: 32767, ry: -32768, lt: 1, rt: 255, ..Default::default() };
        let r = to_ds4(&s);
        // Y invertido: para cima no XInput = 0 no DS4.
        assert_eq!((r.lx, r.ly, r.rx, r.ry), (0, 0, 255, 255));
        assert_eq!((r.l2, r.r2), (1, 255));
        assert_eq!(r.buttons & (ds4::L2 | ds4::R2), ds4::L2 | ds4::R2);
    }

    #[test]
    fn pad_kind_from_query() {
        assert_eq!(PadKind::from_query("xinput"), Some(PadKind::Xinput));
        assert_eq!(PadKind::from_query("dinput"), Some(PadKind::Dinput));
        assert_eq!(PadKind::from_query("DINPUT"), None);
        assert_eq!(PadKind::from_query(""), None);
    }

    #[test]
    fn mock_tracks_kind_and_unplug() {
        let backend = MockBackend::default();
        let p = backend.create(PadKind::Dinput).unwrap();
        assert_eq!(backend.plugged().len(), 1);
        assert_eq!(backend.handles()[0].kind, PadKind::Dinput);
        drop(p);
        assert!(backend.plugged().is_empty());
    }
}
