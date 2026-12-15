//! (v0.5.5) Mouse do PC controlando a tela do celular transmitido.
//!
//! Quando um celular transmite a tela (jogo touch, app ou a tela inteira), o PC que assiste não
//! tem manete para usar: o **mouse** vira o dedo. O player manda pelo canal "input" da conexão
//! (texto JSON, até `sender::MAX_CONTROL_LEN` bytes) eventos de ponteiro com coordenadas
//! **normalizadas** (0 a 1) sobre a imagem transmitida, já descontadas as faixas pretas do
//! `object-fit: contain` (veja `src/composables/pointerMap.ts`):
//!
//! ```json
//! {"type":"pointer","id":0,"action":"down","x":0.5,"y":0.25,"pressure":1.0}
//! {"type":"pointer","action":"scroll","x":0.5,"y":0.5,"dx":0.0,"dy":-0.2}
//! ```
//!
//! - `id`: 0 a 9, o "dedo". O mouse usa sempre 0 (botão esquerdo = toque).
//! - `action`: `down`, `move`, `up`, `cancel` ou `scroll` (roda do mouse = deslize curto).
//! - `pressure`: 0 a 1 (padrão 1). Mouse não tem pressão; canetas e telas touch do PC têm.
//!
//! Este módulo não toca no sistema: valida o que chega de um aparelho remoto e devolve comandos
//! (`TouchCmd`) para o executor nativo (Android: `TouchInjectorService`, um AccessibilityService).
//! Tudo aqui é independente de plataforma e coberto por testes.
//!
//! ## Segurança
//!
//! Injetar toque é controle total do aparelho. Por isso:
//! 1. O dono do celular precisa ligar **Permitir controle pelo mouse** (desligado por padrão,
//!    `StreamService::set_touch_control`) e ativar o serviço de Acessibilidade no Android.
//! 2. Só amigos que já assistem a esta transmissão são ouvidos (autenticados pelo Nick#ID).
//! 3. Um único amigo controla por vez (`TouchRouter`): os dedos de dois aparelhos não se misturam.
//! 4. Coordenadas fora de 0..1, NaN e ids inválidos são descartados/limitados; a taxa de
//!    `move` é limitada; ao desligar a permissão ou o amigo sair, todos os dedos são soltos
//!    (`cancel`), então nenhum toque fica preso na tela.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Dedos simultâneos (ids 0 a 9, como os 10 toques do Android).
pub const MAX_POINTERS: usize = 10;
/// Id reservado ao deslize gerado pela roda do mouse.
pub const SCROLL_ID: u8 = 9;
/// Intervalo mínimo entre dois `move` do mesmo dedo (~120 por segundo).
pub const MIN_MOVE_INTERVAL: Duration = Duration::from_millis(8);
/// Maior deslocamento aceito numa rolagem, em fração da tela.
pub const MAX_SCROLL: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PointerAction {
    Down,
    Move,
    Up,
    Cancel,
    Scroll,
}

/// Evento de ponteiro como chega do aparelho que assiste (ainda não confiável).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct PointerEvent {
    #[serde(default)]
    pub id: u8,
    pub action: PointerAction,
    pub x: f32,
    pub y: f32,
    #[serde(default = "full_pressure")]
    pub pressure: f32,
    #[serde(default)]
    pub dx: f32,
    #[serde(default)]
    pub dy: f32,
}

fn full_pressure() -> f32 {
    1.0
}

/// Ação já validada, para o executor nativo. Sem `scroll`: virou `down`/`move`/`up`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TouchAction {
    Down,
    Move,
    Up,
    Cancel,
}

/// Um toque validado. `x` e `y` ficam entre 0 e 1 sobre a tela inteira do aparelho transmitido.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TouchCmd {
    pub id: u8,
    pub action: TouchAction,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}

/// Coordenada em pixels de uma tela `width` x `height` (o executor Android faz a mesma conta).
pub fn to_pixels(x: f32, y: f32, width: u32, height: u32) -> (i32, i32) {
    let px = (x.clamp(0.0, 1.0) * (width.saturating_sub(1)) as f32).round() as i32;
    let py = (y.clamp(0.0, 1.0) * (height.saturating_sub(1)) as f32).round() as i32;
    (px, py)
}

fn finite(v: f32) -> Option<f32> {
    v.is_finite().then_some(v)
}

/// Estado de um amigo: quais dedos estão na tela e quando cada um se moveu pela última vez.
#[derive(Debug, Default)]
struct Gate {
    down: [bool; MAX_POINTERS],
    last_move: [Option<Instant>; MAX_POINTERS],
    /// Última notícia de cada dedo (inclusive `move` descartado pelo limite de taxa).
    seen: [Option<Instant>; MAX_POINTERS],
}

impl Gate {
    /// Solta os dedos sem notícia há mais de `idle` (o "up" se perdeu no canal sem retransmissão).
    fn expire(&mut self, now: Instant, idle: Duration) -> Vec<TouchCmd> {
        let mut out = Vec::new();
        for id in 0..MAX_POINTERS {
            if self.down[id] && self.seen[id].is_some_and(|t| now.duration_since(t) >= idle) {
                self.down[id] = false;
                self.seen[id] = None;
                self.last_move[id] = None;
                out.push(TouchCmd { id: id as u8, action: TouchAction::Cancel, x: 0.0, y: 0.0, pressure: 0.0 });
            }
        }
        out
    }

    fn any_down(&self) -> bool {
        self.down.iter().any(|&d| d)
    }

    fn apply(&mut self, ev: PointerEvent, now: Instant) -> Vec<TouchCmd> {
        let (Some(x), Some(y)) = (finite(ev.x), finite(ev.y)) else { return Vec::new() };
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        let pressure = finite(ev.pressure).unwrap_or(1.0).clamp(0.0, 1.0);
        let id = usize::from(ev.id);
        let cmd = |id: u8, action, x, y| TouchCmd { id, action, x, y, pressure };

        if ev.action == PointerAction::Scroll {
            // A roda vira um deslize curto do dedo. Só se o dedo reservado estiver livre.
            let sid = usize::from(SCROLL_ID);
            if self.down[sid] {
                return Vec::new();
            }
            let (Some(dx), Some(dy)) = (finite(ev.dx), finite(ev.dy)) else { return Vec::new() };
            let (dx, dy) = (dx.clamp(-MAX_SCROLL, MAX_SCROLL), dy.clamp(-MAX_SCROLL, MAX_SCROLL));
            if dx == 0.0 && dy == 0.0 {
                return Vec::new();
            }
            let (ex, ey) = ((x + dx).clamp(0.0, 1.0), (y + dy).clamp(0.0, 1.0));
            return vec![
                cmd(SCROLL_ID, TouchAction::Down, x, y),
                cmd(SCROLL_ID, TouchAction::Move, ex, ey),
                cmd(SCROLL_ID, TouchAction::Up, ex, ey),
            ];
        }

        // Os ids de 0 a 8 são dos dedos "de verdade"; o 9 é só da rolagem.
        if id >= MAX_POINTERS - 1 {
            return Vec::new();
        }
        match ev.action {
            PointerAction::Down => {
                if self.down[id] {
                    // Segundo "down" sem "up" (evento perdido): trata como movimento.
                    return self.apply(PointerEvent { action: PointerAction::Move, ..ev }, now);
                }
                self.down[id] = true;
                self.last_move[id] = Some(now);
                self.seen[id] = Some(now);
                vec![cmd(ev.id, TouchAction::Down, x, y)]
            }
            PointerAction::Move => {
                if !self.down[id] {
                    return Vec::new();
                }
                self.seen[id] = Some(now);
                if self.last_move[id].is_some_and(|t| now.duration_since(t) < MIN_MOVE_INTERVAL) {
                    return Vec::new();
                }
                self.last_move[id] = Some(now);
                vec![cmd(ev.id, TouchAction::Move, x, y)]
            }
            PointerAction::Up | PointerAction::Cancel => {
                if !self.down[id] {
                    return Vec::new();
                }
                self.down[id] = false;
                self.last_move[id] = None;
                let action = if ev.action == PointerAction::Up { TouchAction::Up } else { TouchAction::Cancel };
                vec![cmd(ev.id, action, x, y)]
            }
            PointerAction::Scroll => Vec::new(),
        }
    }

    /// Solta todos os dedos que ainda estão na tela.
    fn release_all(&mut self) -> Vec<TouchCmd> {
        let mut out = Vec::new();
        for (id, down) in self.down.iter_mut().enumerate() {
            if std::mem::take(down) {
                out.push(TouchCmd { id: id as u8, action: TouchAction::Cancel, x: 0.0, y: 0.0, pressure: 0.0 });
            }
        }
        self.last_move = [None; MAX_POINTERS];
        out
    }
}

/// Reúne o estado de todos os amigos e garante que **um por vez** controla a tela.
#[derive(Debug, Default)]
pub struct TouchRouter {
    gates: BTreeMap<u64, Gate>,
    /// Amigo que está com dedos na tela. Os outros esperam ele soltar.
    owner: Option<u64>,
}

impl TouchRouter {
    /// Valida o evento do amigo `link` e devolve o que o executor nativo deve fazer.
    pub fn apply(&mut self, link: u64, ev: PointerEvent, now: Instant) -> Vec<TouchCmd> {
        if self.owner.is_some_and(|o| o != link) {
            return Vec::new();
        }
        let out = self.gates.entry(link).or_default().apply(ev, now);
        let busy = self.gates.get(&link).is_some_and(Gate::any_down);
        self.owner = busy.then_some(link);
        out
    }

    /// Solta os dedos de um amigo (saiu, caiu ou perdeu a permissão).
    pub fn release(&mut self, link: u64) -> Vec<TouchCmd> {
        let out = self.gates.remove(&link).map(|mut g| g.release_all()).unwrap_or_default();
        if self.owner == Some(link) {
            self.owner = None;
        }
        out
    }

    /// Solta os dedos esquecidos (sem notícia há `idle`). Chamado de tempos em tempos.
    pub fn expire(&mut self, now: Instant, idle: Duration) -> Vec<TouchCmd> {
        let out: Vec<TouchCmd> = self.gates.values_mut().flat_map(|g| g.expire(now, idle)).collect();
        if let Some(o) = self.owner {
            if !self.gates.get(&o).is_some_and(Gate::any_down) {
                self.owner = None;
            }
        }
        out
    }

    /// Solta tudo (permissão desligada ou transmissão encerrada).
    pub fn release_all(&mut self) -> Vec<TouchCmd> {
        self.owner = None;
        std::mem::take(&mut self.gates).into_values().flat_map(|mut g| g.release_all()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(action: PointerAction, x: f32, y: f32) -> PointerEvent {
        PointerEvent { id: 0, action, x, y, pressure: 1.0, dx: 0.0, dy: 0.0 }
    }

    fn t(ms: u64, base: Instant) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn a_click_and_drag_becomes_down_move_up() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        let down = r.apply(1, ev(PointerAction::Down, 0.2, 0.3), t0);
        assert_eq!(down, vec![TouchCmd { id: 0, action: TouchAction::Down, x: 0.2, y: 0.3, pressure: 1.0 }]);
        let mv = r.apply(1, ev(PointerAction::Move, 0.4, 0.3), t(20, t0));
        assert_eq!(mv.len(), 1);
        assert_eq!(mv[0].action, TouchAction::Move);
        let up = r.apply(1, ev(PointerAction::Up, 0.4, 0.3), t(40, t0));
        assert_eq!(up[0].action, TouchAction::Up);
    }

    #[test]
    fn move_without_down_and_up_without_down_are_ignored() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        assert!(r.apply(1, ev(PointerAction::Move, 0.1, 0.1), t0).is_empty());
        assert!(r.apply(1, ev(PointerAction::Up, 0.1, 0.1), t0).is_empty());
    }

    #[test]
    fn hover_moves_faster_than_the_limit_are_dropped_but_up_always_passes() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        r.apply(1, ev(PointerAction::Down, 0.5, 0.5), t0);
        assert!(r.apply(1, ev(PointerAction::Move, 0.51, 0.5), t(2, t0)).is_empty(), "2 ms: abaixo do limite");
        assert_eq!(r.apply(1, ev(PointerAction::Move, 0.52, 0.5), t(10, t0)).len(), 1);
        assert_eq!(r.apply(1, ev(PointerAction::Up, 0.52, 0.5), t(11, t0)).len(), 1, "soltar nunca é limitado");
    }

    #[test]
    fn coordinates_are_clamped_and_non_finite_values_are_rejected() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        let c = r.apply(1, ev(PointerAction::Down, 1.7, -3.0), t0);
        assert_eq!((c[0].x, c[0].y), (1.0, 0.0));
        r.release_all();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(r.apply(1, ev(PointerAction::Down, bad, 0.5), t0).is_empty());
            assert!(r.apply(1, ev(PointerAction::Down, 0.5, bad), t0).is_empty());
        }
        // Pressão inválida vira 1; fora da faixa é limitada.
        let mut e = ev(PointerAction::Down, 0.5, 0.5);
        e.pressure = f32::NAN;
        assert_eq!(r.apply(1, e, t0)[0].pressure, 1.0);
        r.release_all();
        e.pressure = 9.0;
        assert_eq!(r.apply(1, e, t0)[0].pressure, 1.0);
    }

    #[test]
    fn invalid_pointer_ids_are_dropped() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        let mut e = ev(PointerAction::Down, 0.5, 0.5);
        e.id = 9; // reservado à rolagem
        assert!(r.apply(1, e, t0).is_empty());
        e.id = 200;
        assert!(r.apply(1, e, t0).is_empty());
        e.id = 8;
        assert_eq!(r.apply(1, e, t0).len(), 1);
    }

    #[test]
    fn a_duplicate_down_is_treated_as_a_move() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        r.apply(1, ev(PointerAction::Down, 0.1, 0.1), t0);
        let c = r.apply(1, ev(PointerAction::Down, 0.3, 0.3), t(20, t0));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].action, TouchAction::Move);
    }

    #[test]
    fn the_wheel_becomes_a_short_swipe_and_is_clamped() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        let mut e = ev(PointerAction::Scroll, 0.5, 0.8);
        e.dy = -5.0; // pedido absurdo: limitado a MAX_SCROLL
        let c = r.apply(1, e, t0);
        assert_eq!(c.iter().map(|c| c.action).collect::<Vec<_>>(), [TouchAction::Down, TouchAction::Move, TouchAction::Up]);
        assert!(c.iter().all(|c| c.id == SCROLL_ID));
        assert!((c[1].y - 0.3).abs() < 1e-6, "0,8 - 0,5");
        // Sem deslocamento, nada a fazer.
        assert!(r.apply(1, ev(PointerAction::Scroll, 0.5, 0.5), t0).is_empty());
    }

    #[test]
    fn only_one_friend_controls_at_a_time() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        assert_eq!(r.apply(1, ev(PointerAction::Down, 0.1, 0.1), t0).len(), 1);
        assert!(r.apply(2, ev(PointerAction::Down, 0.9, 0.9), t0).is_empty(), "o amigo 2 espera");
        r.apply(1, ev(PointerAction::Up, 0.1, 0.1), t(30, t0));
        assert_eq!(r.apply(2, ev(PointerAction::Down, 0.9, 0.9), t(40, t0)).len(), 1, "agora é a vez dele");
    }

    #[test]
    fn releasing_a_friend_or_everyone_cancels_the_fingers_still_down() {
        let t0 = Instant::now();
        let mut r = TouchRouter::default();
        r.apply(1, ev(PointerAction::Down, 0.1, 0.1), t0);
        let mut second = ev(PointerAction::Down, 0.2, 0.2);
        second.id = 1;
        r.apply(1, second, t0);
        let out = r.release(1);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|c| c.action == TouchAction::Cancel));
        assert!(r.release(1).is_empty(), "nada sobrou");
        r.apply(2, ev(PointerAction::Down, 0.5, 0.5), t0);
        assert_eq!(r.release_all().len(), 1);
        assert!(r.apply(2, ev(PointerAction::Move, 0.6, 0.6), t(50, t0)).is_empty(), "o dedo foi solto");
    }

    #[test]
    fn a_finger_with_no_news_is_released_but_a_held_one_is_not() {
        let t0 = Instant::now();
        let idle = Duration::from_millis(1500);
        let mut r = TouchRouter::default();
        r.apply(1, ev(PointerAction::Down, 0.5, 0.5), t0);
        // O mouse parado com o botão apertado continua mandando (mesmo um `move` limitado conta).
        r.apply(1, ev(PointerAction::Move, 0.5, 0.5), t(1000, t0));
        assert!(r.expire(t(2000, t0), idle).is_empty(), "teve notícia há 1 s");
        let out = r.expire(t(2600, t0), idle);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].action, TouchAction::Cancel);
        // O dono foi liberado: outro amigo pode controlar.
        assert_eq!(r.apply(2, ev(PointerAction::Down, 0.1, 0.1), t(2700, t0)).len(), 1);
    }

    #[test]
    fn json_from_the_player_is_parsed_with_defaults() {
        let e: PointerEvent = serde_json::from_str(r#"{"type":"pointer","action":"down","x":0.5,"y":0.25}"#).unwrap();
        assert_eq!((e.id, e.action, e.pressure), (0, PointerAction::Down, 1.0));
        assert!(serde_json::from_str::<PointerEvent>(r#"{"action":"explode","x":0,"y":0}"#).is_err());
        assert!(serde_json::from_str::<PointerEvent>(r#"{"action":"down","x":"a","y":0}"#).is_err());
    }

    #[test]
    fn pixel_mapping_covers_the_whole_screen() {
        assert_eq!(to_pixels(0.0, 0.0, 1080, 2400), (0, 0));
        assert_eq!(to_pixels(1.0, 1.0, 1080, 2400), (1079, 2399));
        assert_eq!(to_pixels(0.5, 0.5, 1081, 2401), (540, 1200));
        assert_eq!(to_pixels(9.0, -1.0, 100, 100), (99, 0));
        assert_eq!(to_pixels(0.5, 0.5, 0, 0), (0, 0));
    }
}
