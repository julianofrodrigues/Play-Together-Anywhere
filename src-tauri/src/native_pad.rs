//! (v0.5.2) Manete física lida pelo código nativo do celular.
//!
//! No Android (InputManager, `KeyEvent`/`MotionEvent`) e no iOS (GameController), o código nativo
//! do plugin `tauri-plugin-pta-controller` lê a manete e entrega o estado **cru** ao Rust por JNI
//! ou FFI, sem passar pela WebView. Assim a entrada continua chegando ao PC mesmo com a WebView
//! pausada (app em segundo plano, tela apagando). Este módulo converte esse estado no pacote de
//! 16 bytes do protocolo (`protocol.rs`), com o mesmo tratamento do app do PC e da página do
//! celular: zona morta radial de 0,15 com reescala, gatilho abaixo de 5% conta como solto.
//!
//! Convenção do estado cru (igual nos dois sistemas; o Swift inverte o Y antes de enviar):
//! - analógicos de -1 a 1, **Y positivo = para baixo** (como o Android entrega);
//! - gatilhos de 0 a 1;
//! - botões já na máscara do XInput (`protocol::buttons`).
//!
//! Fica compilado em todas as plataformas para os testes rodarem no Desktop; só o celular usa.

//!
//! (v0.5.3) **Remote Play:** enquanto o celular assiste à transmissão do PC, a manete precisa ir
//! pelo canal "input" da transmissão (o mesmo do toque), que tem prioridade sobre a sessão da sala
//! no PC. Esse canal mora na WebView, então, só durante o Remote Play (`native_pad_forward(true)`),
//! cada pacote da manete também é entregue à interface pelo evento `native-pad-input`. A sessão da
//! sala continua recebendo os pacotes como antes (se a WebView pausar, ela assume sozinha).

#![cfg_attr(not(mobile), allow(dead_code))]

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use crate::protocol::{buttons, InputPacket, PadState, FLAG_DINPUT, FLAG_PHYSICAL_GAMEPAD, PACKET_LEN};

/// Mesmo nome de `NATIVE_PAD_EVENT` em src/composables/useNativePad.ts.
pub const NATIVE_PAD_EVENT: &str = "native-pad-input";

static FORWARD_TO_UI: AtomicBool = AtomicBool::new(false);
/// (v0.5.4) O usuário escolheu o modo D-Input (PlayStation) no controle do app.
static DINPUT: AtomicBool = AtomicBool::new(false);

/// (v0.5.4) Modo D-Input escolhido na interface (vale para a manete nativa também).
pub fn dinput_enabled() -> bool {
    DINPUT.load(Ordering::Acquire)
}

/// (v0.5.4) A interface trocou entre XInput (Xbox) e D-Input (PlayStation). A manete física
/// lida pelo código nativo passa a levar o bit `FLAG_DINPUT`, como o toque e a Gamepad API.
#[tauri::command]
pub fn native_pad_layout(dinput: bool) {
    DINPUT.store(dinput, Ordering::Release);
}

/// Pacote da manete física entregue à interface durante o Remote Play.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ForwardedPad {
    pub connected: bool,
    /// Pacote de 16 bytes de `protocol.rs`.
    pub packet: Vec<u8>,
}

/// A interface pediu os pacotes da manete (Remote Play aberto).
pub fn forward_enabled() -> bool {
    FORWARD_TO_UI.load(Ordering::Acquire)
}

/// (v0.5.3) Liga ou desliga a entrega da manete física à interface. No Desktop não tem efeito
/// (não há manete nativa), mas o comando existe para a interface ser a mesma.
#[tauri::command]
pub fn native_pad_forward(on: bool) {
    FORWARD_TO_UI.store(on, Ordering::Release);
}

/// Mesma zona morta de `src/composables/friendPacket.ts`.
pub const STICK_DEADZONE: f32 = 0.15;
/// Gatilho solto às vezes descansa em 0,02 a 0,04.
pub const TRIGGER_DEADZONE: f32 = 0.05;

/// Estado cru enviado pelo código nativo.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RawPad {
    /// Há uma manete física conectada e escolhida.
    pub connected: bool,
    pub buttons: u16,
    pub lt: f32,
    pub rt: f32,
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
}

fn finite(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Zona morta radial com reescala: sem "salto" ao sair dela.
fn stick(x: f32, y: f32) -> (f32, f32) {
    let (x, y) = (finite(x), finite(y));
    let mag = (x * x + y * y).sqrt();
    if mag < STICK_DEADZONE {
        return (0.0, 0.0);
    }
    let k = ((mag - STICK_DEADZONE) / (1.0 - STICK_DEADZONE)).min(1.0) / mag;
    (x * k, y * k)
}

fn axis(v: f32) -> i16 {
    (finite(v) * 32767.0).round() as i16
}

fn trigger(v: f32) -> u8 {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    if v < TRIGGER_DEADZONE {
        0
    } else {
        (v * 255.0).round() as u8
    }
}

/// Estado no formato do protocolo. Sem manete conectada, o estado é neutro (soltar tudo).
pub fn to_state(raw: &RawPad) -> PadState {
    if !raw.connected {
        return PadState::default();
    }
    let (lx, ly) = stick(raw.lx, raw.ly);
    let (rx, ry) = stick(raw.rx, raw.ry);
    PadState {
        buttons: raw.buttons & buttons::VALID,
        lt: trigger(raw.lt),
        rt: trigger(raw.rt),
        lx: axis(lx),
        // No protocolo (XInput), positivo = para cima.
        ly: axis(-ly),
        rx: axis(rx),
        ry: axis(-ry),
    }
}

/// Pacote de 16 bytes. Com manete, leva a flag de manete física; sem ela, sai neutro e sem a flag
/// (o PC do amigo volta a mostrar "Toque").
pub fn to_packet(raw: &RawPad, seq: u16) -> [u8; PACKET_LEN] {
    to_packet_with(raw, seq, dinput_enabled())
}

/// (v0.5.4) `to_packet` com o modo explícito (D-Input liga o bit `FLAG_DINPUT`).
pub fn to_packet_with(raw: &RawPad, seq: u16, dinput: bool) -> [u8; PACKET_LEN] {
    let mut flags = if raw.connected { FLAG_PHYSICAL_GAMEPAD } else { 0 };
    if dinput {
        flags |= FLAG_DINPUT;
    }
    InputPacket { flags, state: to_state(raw), seq }.encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> RawPad {
        RawPad { connected: true, ..Default::default() }
    }

    #[test]
    fn neutral_when_disconnected_even_with_stale_values() {
        let raw = RawPad { connected: false, buttons: buttons::A, lt: 1.0, lx: 1.0, ..Default::default() };
        let p = InputPacket::decode(&to_packet(&raw, 7)).unwrap();
        assert_eq!(p.state, PadState::default());
        assert!(!p.is_physical());
        assert_eq!(p.seq, 7);
    }

    #[test]
    fn physical_flag_and_buttons() {
        let raw = RawPad { buttons: buttons::A | buttons::HOME | 0x0800, ..pad() };
        let p = InputPacket::decode(&to_packet(&raw, 0)).unwrap();
        assert!(p.is_physical());
        assert_eq!(p.state.buttons, buttons::A | buttons::HOME, "bit sem uso é descartado");
    }

    #[test]
    fn y_is_inverted_to_xinput_convention() {
        // Android: Y positivo = para baixo. Analógico todo para cima.
        let s = to_state(&RawPad { ly: -1.0, ry: 1.0, ..pad() });
        assert_eq!(s.ly, 32767);
        assert_eq!(s.ry, -32767);
    }

    #[test]
    fn radial_deadzone_removes_drift_and_rescales() {
        let s = to_state(&RawPad { lx: 0.1, ly: 0.08, ..pad() });
        assert_eq!((s.lx, s.ly), (0, 0), "drift dentro da zona morta");
        let s = to_state(&RawPad { lx: 1.0, ..pad() });
        assert_eq!(s.lx, 32767, "fim de curso continua no máximo");
        let s = to_state(&RawPad { lx: 0.16, ..pad() });
        assert!(s.lx > 0 && s.lx < 1000, "logo após a zona morta começa perto de zero: {}", s.lx);
    }

    /// (v0.5.3) Remote Play: a entrega à interface só liga quando pedida, e o formato do evento é
    /// o que src/composables/useNativePad.ts espera (`connected` + `packet` com 16 números).
    #[test]
    fn forwarding_to_the_ui_is_opt_in_and_serializes_as_expected() {
        assert!(!forward_enabled(), "desligado por padrão");
        native_pad_forward(true);
        assert!(forward_enabled());
        native_pad_forward(false);
        assert!(!forward_enabled());

        let packet = to_packet(&RawPad { buttons: buttons::A, ..pad() }, 3).to_vec();
        let json = serde_json::to_value(ForwardedPad { connected: true, packet: packet.clone() }).unwrap();
        assert_eq!(json["connected"], true);
        assert_eq!(json["packet"].as_array().map(Vec::len), Some(PACKET_LEN));
        assert_eq!(json["packet"][0], packet[0]);
    }

    /// (v0.5.4) D-Input escolhido no app: a manete nativa também pede o DualShock 4 no PC.
    #[test]
    fn dinput_layout_sets_only_the_mode_flag() {
        let raw = RawPad { buttons: buttons::A, ..pad() };
        let x = InputPacket::decode(&to_packet_with(&raw, 1, false)).unwrap();
        let d = InputPacket::decode(&to_packet_with(&raw, 1, true)).unwrap();
        assert!(!x.is_dinput() && d.is_dinput());
        assert!(d.is_physical());
        assert_eq!(x.state, d.state, "os botões não mudam com o modo");
        // Sem manete: neutro, sem a flag física, mas mantendo o modo.
        let n = InputPacket::decode(&to_packet_with(&RawPad::default(), 2, true)).unwrap();
        assert!(n.is_dinput() && !n.is_physical());
    }

    #[test]
    fn triggers_and_garbage_values() {
        let s = to_state(&RawPad { lt: 0.03, rt: 1.0, ..pad() });
        assert_eq!((s.lt, s.rt), (0, 255));
        let s = to_state(&RawPad { lt: f32::NAN, lx: f32::INFINITY, ry: -7.0, ..pad() });
        assert_eq!(s.lt, 0);
        assert_eq!(s.lx, 0);
        assert_eq!(s.ry, 32767, "valor fora da faixa é limitado");
    }
}
