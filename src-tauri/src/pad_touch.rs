//! (v0.5.5) Hub Multi-Controles: botões e analógicos dos outros jogadores viram **toques na tela
//! do celular Host**.
//!
//! Um celular Host que roda um jogo touch não tem controle virtual do Windows (ViGEmBus) para
//! receber os comandos dos amigos. Em vez disso, cada botão e analógico dos slots P2 a P4 (e do
//! P1, se estiver livre) é mapeado para um ponto da tela, e o que o jogador aperta vira um
//! dedo nesse ponto, como num app de "mapeamento de controle" para jogos touch.
//!
//! - **Botão:** aperta = dedo desce no ponto; solta = dedo sobe.
//! - **Analógico:** fora da zona morta, o dedo desce no centro do analógico virtual do jogo e se
//!   afasta do centro na direção e na intensidade do analógico físico (Y positivo no protocolo
//!   é "para cima", e a tela cresce para baixo). Voltando ao centro, o dedo sobe. O direcional
//!   (D-pad) vale como analógico esquerdo enquanto o analógico esquerdo está parado.
//! - **Gatilhos:** LT e RT são botões (apertados acima de `TRIGGER_ON`).
//!
//! Os dedos usam ids de 100 a 139 (`finger_id`), separados dos ids 0 a 9 do mouse do PC
//! (`stream/touch.rs`): os dois podem agir ao mesmo tempo sem se confundir. O executor nativo
//! (Android `TouchInjectorService`) trata os dois da mesma forma.
//!
//! O layout padrão serve para jogos em paisagem com analógicos nos cantos de baixo e botões à
//! direita. Cada jogo é diferente: um layout próprio vale se estiver em `pad-touch.json` na
//! pasta de dados do app (`PadTouchMap`, validado ao carregar).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::controllers::Hub;
use crate::protocol::{buttons, PadState};
use crate::stream::touch::{TouchAction, TouchCmd};
use crate::stream::TouchSink;

/// Primeiro id de dedo deste módulo (os de 0 a 9 são do mouse do PC).
pub const FINGER_BASE: u8 = 100;
/// Controles por slot: 2 analógicos + até 8 botões.
pub const CONTROLS_PER_SLOT: u8 = 10;
pub const MAX_BUTTONS: usize = 8;
/// Zona morta radial dos analógicos, em fração do curso.
pub const STICK_DEADZONE: f32 = 0.2;
/// Gatilho apertado acima disto (0 a 255).
pub const TRIGGER_ON: u8 = 128;
/// Mudança mínima de posição que gera um novo `move` (evita inundar o executor).
const MOVE_EPSILON: f32 = 0.004;
const AXIS_MAX: f32 = 32767.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StickMap {
    /// Centro do analógico virtual do jogo, em fração da tela.
    pub center: Point,
    /// Alcance máximo do dedo a partir do centro, em fração da tela.
    pub radius: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ButtonMap {
    /// Máscara de `protocol::buttons`, ou `LT`/`RT` (veja `Trigger`).
    #[serde(flatten)]
    pub source: ButtonSource,
    pub at: Point,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonSource {
    Button { mask: u16 },
    LeftTrigger,
    RightTrigger,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PadTouchMap {
    pub left_stick: Option<StickMap>,
    pub right_stick: Option<StickMap>,
    pub buttons: Vec<ButtonMap>,
}

impl Default for PadTouchMap {
    /// Paisagem: analógicos nos cantos de baixo, ações à direita, ombros no alto.
    fn default() -> Self {
        let b = |mask, x, y| ButtonMap { source: ButtonSource::Button { mask }, at: Point { x, y } };
        Self {
            left_stick: Some(StickMap { center: Point { x: 0.16, y: 0.70 }, radius: 0.10 }),
            right_stick: Some(StickMap { center: Point { x: 0.62, y: 0.70 }, radius: 0.10 }),
            buttons: vec![
                b(buttons::A, 0.90, 0.78),
                b(buttons::B, 0.96, 0.62),
                b(buttons::X, 0.84, 0.62),
                b(buttons::Y, 0.90, 0.46),
                b(buttons::LB, 0.06, 0.12),
                b(buttons::RB, 0.94, 0.12),
                ButtonMap { source: ButtonSource::LeftTrigger, at: Point { x: 0.06, y: 0.28 } },
                ButtonMap { source: ButtonSource::RightTrigger, at: Point { x: 0.94, y: 0.28 } },
            ],
        }
    }
}

impl PadTouchMap {
    /// Confere um layout vindo de fora (arquivo): coordenadas finitas dentro da tela, no máximo
    /// `MAX_BUTTONS` botões, raios razoáveis. Devolve o layout com os valores limitados.
    pub fn sanitized(mut self) -> Result<Self, String> {
        fn pt(p: Point) -> Result<Point, String> {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err("O layout tem uma coordenada inválida.".into());
            }
            Ok(Point { x: p.x.clamp(0.0, 1.0), y: p.y.clamp(0.0, 1.0) })
        }
        fn stick(s: Option<StickMap>) -> Result<Option<StickMap>, String> {
            s.map(|s| {
                if !s.radius.is_finite() {
                    return Err("O layout tem um raio inválido.".to_string());
                }
                Ok(StickMap { center: pt(s.center)?, radius: s.radius.clamp(0.01, 0.4) })
            })
            .transpose()
        }
        if self.buttons.len() > MAX_BUTTONS {
            return Err(format!("O layout aceita no máximo {MAX_BUTTONS} botões."));
        }
        self.left_stick = stick(self.left_stick)?;
        self.right_stick = stick(self.right_stick)?;
        for b in &mut self.buttons {
            b.at = pt(b.at)?;
            if let ButtonSource::Button { mask } = &mut b.source {
                *mask &= buttons::VALID;
            }
        }
        Ok(self)
    }
}

/// Id do dedo do controle `control` (0 = analógico esquerdo, 1 = direito, 2.. = botões) do `slot` (1 a 4).
pub fn finger_id(slot: u8, control: u8) -> u8 {
    FINGER_BASE + (slot.clamp(1, 4) - 1) * CONTROLS_PER_SLOT + control.min(CONTROLS_PER_SLOT - 1)
}

#[derive(Debug, Default, Clone, Copy)]
struct StickState {
    down: bool,
    at: Option<Point>,
}

#[derive(Debug, Default)]
struct SlotState {
    sticks: [StickState; 2],
    buttons: [bool; MAX_BUTTONS],
}

/// Converte o estado dos controles em toques. Sem I/O: o resultado vai para o `TouchSink`.
#[derive(Debug)]
pub struct PadTouchMapper {
    map: PadTouchMap,
    enabled: bool,
    slots: BTreeMap<u8, SlotState>,
}

impl PadTouchMapper {
    pub fn new(map: PadTouchMap) -> Self {
        Self { map, enabled: false, slots: BTreeMap::new() }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Liga ou desliga. Desligar solta todos os dedos.
    pub fn set_enabled(&mut self, on: bool) -> Vec<TouchCmd> {
        if self.enabled == on {
            return Vec::new();
        }
        self.enabled = on;
        if on {
            Vec::new()
        } else {
            self.release_all()
        }
    }

    /// Troca o layout. Os dedos em uso sobem antes (o ponto antigo não serve mais).
    pub fn set_map(&mut self, map: PadTouchMap) -> Vec<TouchCmd> {
        let out = self.release_all();
        self.map = map;
        out
    }

    pub fn release_all(&mut self) -> Vec<TouchCmd> {
        let slots: Vec<u8> = self.slots.keys().copied().collect();
        slots.into_iter().flat_map(|s| self.feed_inner(s, PadState::default())).collect()
    }

    /// Novo estado do controle do `slot` (1 a 4). Estado neutro solta tudo daquele slot.
    pub fn feed(&mut self, slot: u8, state: PadState) -> Vec<TouchCmd> {
        if !self.enabled && !self.slots.contains_key(&slot) {
            return Vec::new();
        }
        // Desligado: só o que já estava apertado é solto (nunca começa um toque novo).
        let state = if self.enabled { state } else { PadState::default() };
        self.feed_inner(slot, state)
    }

    fn feed_inner(&mut self, slot: u8, state: PadState) -> Vec<TouchCmd> {
        if !(1..=4).contains(&slot) {
            return Vec::new();
        }
        let map = self.map.clone();
        let st = self.slots.entry(slot).or_default();
        let mut out = Vec::new();

        // Direcional vale como analógico esquerdo enquanto o analógico esquerdo está parado.
        let (mut lx, mut ly) = (f32::from(state.lx) / AXIS_MAX, f32::from(state.ly) / AXIS_MAX);
        if magnitude(lx, ly) < STICK_DEADZONE {
            let dx = f32::from(u8::from(state.buttons & buttons::DPAD_RIGHT != 0)) - f32::from(u8::from(state.buttons & buttons::DPAD_LEFT != 0));
            let dy = f32::from(u8::from(state.buttons & buttons::DPAD_UP != 0)) - f32::from(u8::from(state.buttons & buttons::DPAD_DOWN != 0));
            if dx != 0.0 || dy != 0.0 {
                let n = magnitude(dx, dy);
                (lx, ly) = (dx / n, dy / n);
            }
        }
        let (rx, ry) = (f32::from(state.rx) / AXIS_MAX, f32::from(state.ry) / AXIS_MAX);

        for (i, (stick, (x, y))) in [(map.left_stick, (lx, ly)), (map.right_stick, (rx, ry))].into_iter().enumerate() {
            let id = finger_id(slot, i as u8);
            let s = &mut st.sticks[i];
            let m = magnitude(x, y).min(1.0);
            let active = stick.is_some() && m >= STICK_DEADZONE;
            match (active, stick) {
                (true, Some(stick)) => {
                    // Reescala: fora da zona morta o curso recomeça do zero (sem salto).
                    let scale = (m - STICK_DEADZONE) / (1.0 - STICK_DEADZONE);
                    let (ux, uy) = (x / magnitude(x, y), y / magnitude(x, y));
                    let target = Point {
                        x: (stick.center.x + ux * scale * stick.radius).clamp(0.0, 1.0),
                        // Protocolo: Y positivo = para cima. Tela: Y cresce para baixo.
                        y: (stick.center.y - uy * scale * stick.radius).clamp(0.0, 1.0),
                    };
                    if !s.down {
                        s.down = true;
                        s.at = Some(stick.center);
                        out.push(cmd(id, TouchAction::Down, stick.center));
                    }
                    if s.at.map_or(true, |p| (p.x - target.x).abs() > MOVE_EPSILON || (p.y - target.y).abs() > MOVE_EPSILON) {
                        s.at = Some(target);
                        out.push(cmd(id, TouchAction::Move, target));
                    }
                }
                _ => {
                    if s.down {
                        let at = s.at.unwrap_or(Point { x: 0.5, y: 0.5 });
                        out.push(cmd(id, TouchAction::Up, at));
                        *s = StickState::default();
                    }
                }
            }
        }

        for (i, b) in map.buttons.iter().take(MAX_BUTTONS).enumerate() {
            let on = match b.source {
                ButtonSource::Button { mask } => mask != 0 && state.buttons & mask == mask,
                ButtonSource::LeftTrigger => state.lt >= TRIGGER_ON,
                ButtonSource::RightTrigger => state.rt >= TRIGGER_ON,
            };
            if on != st.buttons[i] {
                st.buttons[i] = on;
                let action = if on { TouchAction::Down } else { TouchAction::Up };
                out.push(cmd(finger_id(slot, 2 + i as u8), action, b.at));
            }
        }

        // Slot todo neutro: esquece o estado para não crescer à toa.
        if st.sticks.iter().all(|s| !s.down) && st.buttons.iter().all(|b| !b) {
            self.slots.remove(&slot);
        }
        out
    }
}

fn magnitude(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt().max(f32::EPSILON)
}

fn cmd(id: u8, action: TouchAction, p: Point) -> TouchCmd {
    TouchCmd { id, action, x: p.x, y: p.y, pressure: if action == TouchAction::Up { 0.0 } else { 1.0 } }
}

// ---------------------------------------------------------------------------
// Serviço do Hub no celular (liga o Hub aos toques e guarda as opções do modo Hub)
// ---------------------------------------------------------------------------

/// Opções do modo Hub vistas pela interface.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HubMobileStatus {
    /// Este aparelho sabe executar toques (celular com o executor nativo ligado).
    pub available: bool,
    /// O P1 é do celular Host: quem entra começa no P2.
    pub host_slot: bool,
    /// Botões e analógicos dos outros jogadores viram toques nesta tela.
    pub pad_touch: bool,
}

pub struct HubMobile {
    hub: Arc<Hub>,
    mapper: Mutex<PadTouchMapper>,
    sink: Mutex<Option<TouchSink>>,
    host_slot: AtomicBool,
}

impl HubMobile {
    pub fn new(hub: Arc<Hub>, map: PadTouchMap) -> Arc<Self> {
        Arc::new(Self { hub, mapper: Mutex::new(PadTouchMapper::new(map)), sink: Mutex::new(None), host_slot: AtomicBool::new(false) })
    }

    /// Liga o Hub ao executor de toques (só no celular). Antes disto, nada é executado.
    pub fn attach(self: &Arc<Self>, sink: TouchSink) {
        *self.sink.lock().unwrap_or_else(|p| p.into_inner()) = Some(sink);
        let me = Arc::downgrade(self);
        self.hub.set_input_tap(Some(Arc::new(move |slot, state| {
            if let Some(me) = me.upgrade() {
                me.feed(slot, state);
            }
        })));
    }

    fn run(&self, cmds: Vec<TouchCmd>) {
        if cmds.is_empty() {
            return;
        }
        if let Some(sink) = self.sink.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            sink(&cmds);
        }
    }

    fn feed(&self, slot: u8, state: PadState) {
        let cmds = self.mapper.lock().unwrap_or_else(|p| p.into_inner()).feed(slot, state);
        self.run(cmds);
    }

    pub fn status(&self) -> HubMobileStatus {
        HubMobileStatus {
            available: self.sink.lock().unwrap_or_else(|p| p.into_inner()).is_some(),
            host_slot: self.host_slot.load(Ordering::Relaxed),
            pad_touch: self.mapper.lock().unwrap_or_else(|p| p.into_inner()).enabled(),
        }
    }

    pub fn set(&self, host_slot: bool, pad_touch: bool) -> Result<HubMobileStatus, String> {
        if pad_touch && !self.status().available {
            return Err("Este aparelho não executa toques. Ative o serviço de Acessibilidade do Play Together Anywhere.".into());
        }
        self.host_slot.store(host_slot, Ordering::Relaxed);
        self.hub.set_host_slot_reserved(host_slot);
        let cmds = self.mapper.lock().unwrap_or_else(|p| p.into_inner()).set_enabled(pad_touch);
        self.run(cmds);
        Ok(self.status())
    }
}

#[tauri::command]
pub fn hub_mobile_status(svc: State<'_, Arc<HubMobile>>) -> HubMobileStatus {
    svc.status()
}

#[tauri::command]
pub fn hub_mobile_set(svc: State<'_, Arc<HubMobile>>, host_slot: bool, pad_touch: bool) -> Result<HubMobileStatus, String> {
    svc.set(host_slot, pad_touch)
}

/// Lê o layout próprio de `pad-touch.json`; sem arquivo ou com erro, usa o padrão.
pub fn load_map(path: &std::path::Path) -> PadTouchMap {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<PadTouchMap>(&t).ok())
        .and_then(|m| m.sanitized().ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> PadTouchMapper {
        let mut m = PadTouchMapper::new(PadTouchMap::default());
        m.set_enabled(true);
        m
    }

    fn pad(f: impl FnOnce(&mut PadState)) -> PadState {
        let mut s = PadState::default();
        f(&mut s);
        s
    }

    #[test]
    fn a_button_press_is_a_finger_down_and_release_is_up() {
        let mut m = on();
        let down = m.feed(2, pad(|s| s.buttons = buttons::A));
        assert_eq!(down.len(), 1);
        assert_eq!((down[0].action, down[0].x, down[0].y), (TouchAction::Down, 0.90, 0.78));
        assert_eq!(down[0].id, finger_id(2, 2));
        assert!(m.feed(2, pad(|s| s.buttons = buttons::A)).is_empty(), "segurar não repete");
        let up = m.feed(2, PadState::default());
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].action, TouchAction::Up);
    }

    #[test]
    fn the_left_stick_drags_a_finger_with_inverted_y_and_a_deadzone() {
        let mut m = on();
        assert!(m.feed(3, pad(|s| s.lx = 3000)).is_empty(), "dentro da zona morta");
        // Para cima (Y positivo no protocolo) com o curso todo: o dedo sobe na tela.
        let c = m.feed(3, pad(|s| s.ly = 32767));
        assert_eq!(c.iter().map(|c| c.action).collect::<Vec<_>>(), [TouchAction::Down, TouchAction::Move]);
        assert_eq!((c[0].x, c[0].y), (0.16, 0.70), "o dedo desce no centro do analógico do jogo");
        assert!((c[1].x - 0.16).abs() < 1e-3 && (c[1].y - 0.60).abs() < 1e-3, "{:?}", c[1]);
        // Voltou ao centro: o dedo sobe.
        let up = m.feed(3, PadState::default());
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].action, TouchAction::Up);
        assert_eq!(up[0].id, finger_id(3, 0));
    }

    #[test]
    fn small_stick_changes_do_not_flood_the_executor() {
        let mut m = on();
        m.feed(2, pad(|s| s.rx = 20000));
        assert!(m.feed(2, pad(|s| s.rx = 20010)).is_empty());
        assert_eq!(m.feed(2, pad(|s| s.rx = 30000)).len(), 1);
    }

    #[test]
    fn the_dpad_acts_as_the_left_stick_only_while_the_stick_is_idle() {
        let mut m = on();
        let c = m.feed(2, pad(|s| s.buttons = buttons::DPAD_RIGHT));
        let last = c.last().unwrap();
        assert!(last.x > 0.16 + 0.08, "foi para a direita: {last:?}");
        assert!((last.y - 0.70).abs() < 1e-3);
        // Com o analógico em uso, o direcional é ignorado.
        let c = m.feed(2, pad(|s| {
            s.buttons = buttons::DPAD_RIGHT;
            s.lx = -32767;
        }));
        assert!(c.last().unwrap().x < 0.16, "manda o analógico");
    }

    #[test]
    fn triggers_work_as_buttons_above_the_threshold() {
        let mut m = on();
        assert!(m.feed(2, pad(|s| s.rt = 100)).is_empty());
        let c = m.feed(2, pad(|s| s.rt = 200));
        assert_eq!((c[0].action, c[0].x), (TouchAction::Down, 0.94));
    }

    #[test]
    fn each_slot_has_its_own_fingers_and_no_collision_with_the_mouse_ids() {
        let mut ids = std::collections::BTreeSet::new();
        for slot in 1..=4 {
            for control in 0..CONTROLS_PER_SLOT {
                assert!(ids.insert(finger_id(slot, control)));
            }
        }
        assert_eq!(ids.len(), 40);
        assert!(*ids.first().unwrap() >= 100, "ids 0 a 9 são do mouse");
        let mut m = on();
        let a = m.feed(2, pad(|s| s.buttons = buttons::A));
        let b = m.feed(3, pad(|s| s.buttons = buttons::A));
        assert_ne!(a[0].id, b[0].id);
    }

    #[test]
    fn disabling_or_changing_the_layout_releases_every_finger() {
        let mut m = on();
        m.feed(2, pad(|s| {
            s.buttons = buttons::A | buttons::B;
            s.lx = 32767;
        }));
        let up = m.set_enabled(false);
        assert_eq!(up.len(), 3, "dois botões e o analógico esquerdo");
        assert!(up.iter().all(|c| c.action == TouchAction::Up));
        assert!(m.feed(2, pad(|s| s.buttons = buttons::A)).is_empty(), "desligado: nada começa");

        let mut m = on();
        m.feed(4, pad(|s| s.buttons = buttons::X));
        assert_eq!(m.set_map(PadTouchMap::default()).len(), 1);
    }

    #[test]
    fn a_device_that_leaves_sends_neutral_and_frees_its_fingers() {
        let mut m = on();
        m.feed(2, pad(|s| s.buttons = buttons::Y));
        let up = m.feed(2, PadState::default());
        assert_eq!(up.len(), 1);
        assert!(m.slots.is_empty(), "estado do slot esquecido");
    }

    #[test]
    fn invalid_slots_are_ignored() {
        let mut m = on();
        assert!(m.feed(0, pad(|s| s.buttons = buttons::A)).is_empty());
        assert!(m.feed(9, pad(|s| s.buttons = buttons::A)).is_empty());
    }

    #[test]
    fn custom_layouts_are_validated() {
        let mut bad = PadTouchMap::default();
        bad.buttons[0].at.x = f32::NAN;
        assert!(bad.sanitized().is_err());
        let mut many = PadTouchMap::default();
        many.buttons.push(many.buttons[0]);
        assert!(many.sanitized().is_err(), "mais de 8 botões");
        let mut wild = PadTouchMap::default();
        wild.buttons[0].at = Point { x: 5.0, y: -2.0 };
        wild.left_stick = Some(StickMap { center: Point { x: 0.5, y: 0.5 }, radius: 9.0 });
        let ok = wild.sanitized().unwrap();
        assert_eq!((ok.buttons[0].at.x, ok.buttons[0].at.y), (1.0, 0.0));
        assert_eq!(ok.left_stick.unwrap().radius, 0.4);
    }

    /// O Hub do celular de ponta a ponta: P1 reservado ao Host, entrada do amigo no P2, botão
    /// vira toque, e sair solta o dedo.
    #[test]
    fn the_phone_hub_reserves_p1_and_turns_friend_input_into_touches() {
        use crate::controllers::{Credential, JoinRequest, LinkKind};
        use crate::gamepad::{MockBackend, PadKind};
        use crate::protocol::InputPacket;
        use tokio::sync::mpsc::unbounded_channel;

        let hub = Arc::new(Hub::new(Arc::new(MockBackend::default())));
        let svc = HubMobile::new(hub.clone(), PadTouchMap::default());
        assert!(!svc.status().available);
        assert!(svc.set(true, true).is_err(), "sem executor de toques o mapeamento não liga");
        assert!(!svc.status().pad_touch);

        let got: Arc<Mutex<Vec<TouchCmd>>> = Default::default();
        let sink_log = got.clone();
        svc.attach(Arc::new(move |c| sink_log.lock().unwrap().extend_from_slice(c)));
        let status = svc.set(true, true).unwrap();
        assert!(status.available && status.host_slot && status.pad_touch);

        let join = |id: &str| {
            let (tx, rx) = unbounded_channel();
            let req = JoinRequest {
                credential: Credential::Approved,
                client_id: id.into(),
                name: "Ana#4821".into(),
                mode: PadKind::Xinput,
                link: LinkKind::Lan,
            };
            (hub.join(req, tx).unwrap(), rx)
        };
        let (ana, _rx1) = join("ana-1");
        assert_eq!(ana.slot, 2, "P1 é do celular Host");
        assert!(hub.snapshot().host_slot_reserved);

        let press = InputPacket { flags: 0, state: pad(|s| s.buttons = buttons::A), seq: 1 }.encode();
        assert!(hub.apply_input(ana.conn_id, &press));
        {
            let log = got.lock().unwrap();
            assert_eq!(log.len(), 1);
            assert_eq!((log[0].id, log[0].action), (finger_id(2, 2), TouchAction::Down));
        }
        // Sair do slot solta o dedo, senão o botão ficaria apertado no jogo.
        hub.leave(ana.conn_id);
        assert_eq!(got.lock().unwrap().last().map(|c| c.action), Some(TouchAction::Up));

        // Desligado o modo Hub, o P1 volta a ser de quem entra e nada mais vira toque.
        let off = svc.set(false, false).unwrap();
        assert!(!off.host_slot && !off.pad_touch);
        let (bia, _rx2) = join("bia-1");
        assert_eq!(bia.slot, 1);
        let before = got.lock().unwrap().len();
        hub.apply_input(bia.conn_id, &press);
        assert_eq!(got.lock().unwrap().len(), before);
    }

    #[test]
    fn layout_files_round_trip_and_fall_back_to_the_default() {
        let json = serde_json::to_string(&PadTouchMap::default()).unwrap();
        assert_eq!(serde_json::from_str::<PadTouchMap>(&json).unwrap(), PadTouchMap::default());
        let dir = std::env::temp_dir().join(format!("pta-padtouch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pad-touch.json");
        assert_eq!(load_map(&path), PadTouchMap::default(), "sem arquivo");
        std::fs::write(&path, "{ não é json").unwrap();
        assert_eq!(load_map(&path), PadTouchMap::default(), "arquivo corrompido");
        let custom = PadTouchMap { left_stick: None, right_stick: None, buttons: vec![] };
        std::fs::write(&path, serde_json::to_string(&custom).unwrap()).unwrap();
        assert_eq!(load_map(&path), custom);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
