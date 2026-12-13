//! (v0.5.4) Controle de congestionamento e de quadros-chave da transmissão.
//!
//! Sem regras de Vue nem de Windows, para os testes rodarem em qualquer sistema.
//!
//! ## Por que existe
//!
//! No teste em LAN (PC transmitindo para um notebook e um tablet pelo Wi-Fi) o
//! atraso ficava alto e o tablet caía para ~10 FPS. A causa provável:
//!
//! 1. A taxa era fixa (20 Mbit/s por amigo na LAN). O Wi-Fi do tablet não
//!    aguentava, os pacotes acumulavam no roteador (atraso) e se perdiam.
//! 2. Cada perda fazia o tablet pedir um quadro-chave (PLI). O quadro-chave é
//!    muitas vezes maior que um quadro comum, então causava mais perda e mais
//!    pedidos: o vídeo vivia de quadros-chave e travava (poucos FPS).
//!
//! `LossController` reduz a taxa quando o receptor relata perda (relatório RTCP
//! "Receiver Report", que todo navegador envia) e sobe de novo aos poucos quando
//! a rede melhora. `KeyframeGate` limita os quadros-chave a um a cada
//! `KEYFRAME_MIN_INTERVAL`, sem perder pedidos: um pedido feito no intervalo
//! fica guardado e é atendido assim que o intervalo passa.

use std::time::{Duration, Instant};

/// Menor taxa que o controle automático escolhe.
pub const AUTO_MIN_BITRATE: u32 = 1_500_000;
/// Perda acima disto (fração de 0 a 1) baixa a taxa.
pub const LOSS_HIGH: f32 = 0.08;
/// Perda abaixo disto conta como rede boa.
pub const LOSS_LOW: f32 = 0.02;
/// Intervalo mínimo entre duas reduções seguidas (o relatório chega a cada ~1 s).
pub const DECREASE_INTERVAL: Duration = Duration::from_millis(400);
/// Tempo de rede boa antes de cada aumento.
pub const INCREASE_AFTER: Duration = Duration::from_millis(1500);
/// Aumento por passo (8%).
pub const INCREASE_STEP: f32 = 1.08;

/// Taxa de vídeo de **um** amigo, estimada pela perda que ele relata.
#[derive(Debug, Clone)]
pub struct LossController {
    max: u32,
    target: u32,
    last_change: Option<Instant>,
    good_since: Option<Instant>,
}

impl LossController {
    /// `max`: a taxa da rota (o controle nunca passa dela).
    pub fn new(max: u32) -> Self {
        let max = max.max(AUTO_MIN_BITRATE);
        Self { max, target: max, last_change: None, good_since: None }
    }

    /// Taxa estimada agora (usada nos testes; a interface só vê o `cap`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn target(&self) -> u32 {
        self.target
    }

    /// Limite a pedir ao codificador: `None` quando a rede aguenta a taxa da rota inteira.
    pub fn cap(&self) -> Option<u32> {
        (self.target < self.max).then_some(self.target)
    }

    /// Um relatório do receptor chegou. `fraction_lost` é o campo do RTCP (0 a 255 = 0% a
    /// ~100%). Devolve `true` se a taxa mudou.
    pub fn on_report(&mut self, fraction_lost: u8, now: Instant) -> bool {
        let loss = f32::from(fraction_lost) / 256.0;
        let before = self.target;
        if loss > LOSS_HIGH {
            self.good_since = None;
            if self.last_change.map_or(true, |t| now.duration_since(t) >= DECREASE_INTERVAL) {
                // Como no GCC do WebRTC: corta proporcional à perda (8% de perda -> -4%,
                // 50% de perda -> -25%), nunca mais da metade de uma vez.
                let factor = (1.0 - 0.5 * loss).max(0.5);
                self.target = ((self.target as f32 * factor) as u32).max(AUTO_MIN_BITRATE);
                self.last_change = Some(now);
            }
        } else if loss < LOSS_LOW {
            let since = *self.good_since.get_or_insert(now);
            let rested = self.last_change.map_or(true, |t| now.duration_since(t) >= INCREASE_AFTER);
            if self.target < self.max && now.duration_since(since) >= INCREASE_AFTER && rested {
                self.target = ((self.target as f32 * INCREASE_STEP) as u32 + 100_000).min(self.max);
                self.last_change = Some(now);
            }
        } else {
            // Perda moderada: segura a taxa onde está.
            self.good_since = None;
        }
        self.target != before
    }
}

/// Menor intervalo entre dois quadros-chave pedidos por quem assiste.
pub const KEYFRAME_MIN_INTERVAL: Duration = Duration::from_millis(500);

/// Limita a frequência dos quadros-chave sem perder pedidos.
#[derive(Debug, Clone, Default)]
pub struct KeyframeGate {
    last: Option<Instant>,
}

impl KeyframeGate {
    /// Há um pedido pendente (`wanted`): pode gerar o quadro-chave agora?
    /// Se sim, marca a hora. Se não, o pedido continua pendente para a próxima vez.
    pub fn allow(&mut self, wanted: bool, now: Instant) -> bool {
        if !wanted {
            return false;
        }
        if self.last.is_some_and(|t| now.duration_since(t) < KEYFRAME_MIN_INTERVAL) {
            return false;
        }
        self.last = Some(now);
        true
    }

    /// O codificador gerou um quadro-chave por conta própria (primeiro quadro, GOP).
    pub fn mark(&mut self, now: Instant) {
        self.last = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: u32 = 20_000_000;

    #[test]
    fn heavy_loss_lowers_the_rate_quickly_but_never_below_the_floor() {
        let t0 = Instant::now();
        let mut c = LossController::new(MAX);
        assert_eq!(c.cap(), None, "começa na taxa da rota, sem limite");
        // 30% de perda: corta ~15% por relatório.
        assert!(c.on_report(77, t0));
        let after_one = c.target();
        assert!(after_one < MAX && after_one > MAX / 2, "{after_one}");
        // Outro relatório cedo demais não corta de novo (evita despencar por rajada).
        assert!(!c.on_report(77, t0 + Duration::from_millis(100)));
        let mut t = t0;
        for _ in 0..100 {
            t += Duration::from_secs(1);
            c.on_report(255, t);
        }
        assert_eq!(c.target(), AUTO_MIN_BITRATE);
        assert_eq!(c.cap(), Some(AUTO_MIN_BITRATE));
    }

    #[test]
    fn good_network_brings_the_rate_back_up_slowly_up_to_the_route_rate() {
        let t0 = Instant::now();
        let mut c = LossController::new(MAX);
        c.on_report(128, t0);
        let low = c.target();
        // Rede boa por pouco tempo: ainda não sobe.
        assert!(!c.on_report(0, t0 + Duration::from_millis(500)));
        let mut t = t0 + Duration::from_millis(500);
        let mut steps = 0;
        while c.cap().is_some() && steps < 1000 {
            t += Duration::from_millis(1000);
            c.on_report(0, t);
            steps += 1;
        }
        assert!(c.target() > low);
        assert_eq!(c.target(), MAX, "nunca passa da taxa da rota");
        assert_eq!(c.cap(), None);
        assert!(steps > 5, "sobe aos poucos ({steps} passos)");
    }

    #[test]
    fn moderate_loss_holds_and_resets_the_good_streak() {
        let t0 = Instant::now();
        let mut c = LossController::new(MAX);
        c.on_report(128, t0);
        let held = c.target();
        assert!(!c.on_report(10, t0 + Duration::from_secs(3)), "~4%: segura");
        assert_eq!(c.target(), held);
        // A sequência boa recomeça depois da perda moderada.
        assert!(!c.on_report(0, t0 + Duration::from_secs(4)));
        assert!(c.on_report(0, t0 + Duration::from_millis(5600)));
    }

    #[test]
    fn tiny_route_rate_is_raised_to_the_floor() {
        let c = LossController::new(10);
        assert_eq!(c.target(), AUTO_MIN_BITRATE);
        assert_eq!(c.cap(), None);
    }

    #[test]
    fn keyframe_requests_are_rate_limited_but_never_lost() {
        let t0 = Instant::now();
        let mut g = KeyframeGate::default();
        assert!(!g.allow(false, t0), "sem pedido, sem quadro-chave");
        assert!(g.allow(true, t0));
        // Uma rajada de pedidos (perda no Wi-Fi) dentro do intervalo: nenhum quadro-chave extra.
        for ms in [10, 50, 200, 499] {
            assert!(!g.allow(true, t0 + Duration::from_millis(ms)), "{ms} ms");
        }
        // O pedido continua pendente e é atendido assim que o intervalo passa.
        assert!(g.allow(true, t0 + KEYFRAME_MIN_INTERVAL));
        g.mark(t0 + Duration::from_secs(5));
        assert!(!g.allow(true, t0 + Duration::from_millis(5100)));
    }
}
