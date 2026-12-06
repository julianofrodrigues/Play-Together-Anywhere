//! Ritmo do áudio: transforma o que o loopback entrega (blocos de tamanho
//! variável, e nada quando o PC está em silêncio) em quadros de 10 ms
//! alinhados ao relógio.
//!
//! Sem isso, os carimbos de tempo do RTP "encolheriam" durante o silêncio e o
//! som ficaria fora de sincronia com o vídeo. Quando falta som, entra silêncio
//! (que o Opus com DTX envia quase sem banda). Quando sobra (mais de 100 ms
//! adiantado), o excesso é descartado para não acumular atraso.

use std::time::Instant;

use super::opus::{CHANNELS, FRAME_SAMPLES, SAMPLE_RATE};

const CHUNK: usize = FRAME_SAMPLES * CHANNELS;
/// Atraso tolerado antes de inserir silêncio (30 ms).
const SILENCE_AFTER: u64 = 3 * FRAME_SAMPLES as u64;
/// Adiantamento máximo antes de descartar o que está no buffer (100 ms).
const MAX_AHEAD: u64 = SAMPLE_RATE as u64 / 10;
/// Depois de um intervalo longo (PC suspenso, por exemplo), pula em vez de enviar tudo de uma vez.
const MAX_CATCH_UP: u64 = SAMPLE_RATE as u64 / 2;

pub struct AudioPacer {
    start: Instant,
    buf: Vec<f32>,
    /// Amostras (por canal) já entregues.
    emitted: u64,
}

impl AudioPacer {
    pub fn new(start: Instant) -> Self {
        Self { start, buf: Vec::with_capacity(CHUNK * 8), emitted: 0 }
    }

    pub fn push(&mut self, pcm: &[f32]) {
        self.buf.extend_from_slice(pcm);
        // Nunca guarda mais de 1 s.
        let max = SAMPLE_RATE as usize * CHANNELS;
        if self.buf.len() > max {
            let cut = self.buf.len() - max;
            self.buf.drain(..cut);
        }
    }

    fn due(&self, now: Instant) -> u64 {
        (now.saturating_duration_since(self.start).as_micros() as u64) * SAMPLE_RATE as u64 / 1_000_000
    }

    /// Próximo quadro de 10 ms, se já for hora.
    pub fn pop(&mut self, now: Instant) -> Option<Vec<f32>> {
        let due = self.due(now);
        if due > self.emitted + MAX_CATCH_UP {
            self.emitted = due - SILENCE_AFTER;
        }
        if self.buf.len() >= CHUNK {
            if self.emitted > due + MAX_AHEAD {
                self.buf.clear();
                return None;
            }
            self.emitted += FRAME_SAMPLES as u64;
            return Some(self.buf.drain(..CHUNK).collect());
        }
        if due > self.emitted + SILENCE_AFTER {
            self.emitted += FRAME_SAMPLES as u64;
            return Some(vec![0.0; CHUNK]);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn drain(p: &mut AudioPacer, now: Instant) -> Vec<Vec<f32>> {
        std::iter::from_fn(|| p.pop(now)).collect()
    }

    #[test]
    fn real_audio_comes_out_in_10ms_chunks() {
        let t0 = Instant::now();
        let mut p = AudioPacer::new(t0);
        p.push(&vec![0.5; CHUNK * 2 + 10]);
        let out = drain(&mut p, t0 + Duration::from_millis(20));
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|c| c.len() == CHUNK && c[0] == 0.5));
    }

    #[test]
    fn silence_fills_the_gap_when_nothing_plays() {
        let t0 = Instant::now();
        let mut p = AudioPacer::new(t0);
        // 100 ms sem som: sai silêncio até ficar a no máximo 30 ms do relógio.
        let out = drain(&mut p, t0 + Duration::from_millis(100));
        assert_eq!(out.len(), 7);
        assert!(out.iter().all(|c| c.iter().all(|&s| s == 0.0)));
    }

    #[test]
    fn excess_audio_is_dropped_instead_of_adding_delay() {
        let t0 = Instant::now();
        let mut p = AudioPacer::new(t0);
        p.push(&vec![0.1; CHUNK * 30]);
        // No instante zero, aceita até 100 ms adiantado e descarta o resto.
        let out = drain(&mut p, t0);
        assert_eq!(out.len(), 11);
        assert!(p.pop(t0).is_none());
    }

    #[test]
    fn long_pause_skips_ahead_without_a_burst() {
        let t0 = Instant::now();
        let mut p = AudioPacer::new(t0);
        let out = drain(&mut p, t0 + Duration::from_secs(5));
        assert!(out.len() <= 1, "{} quadros de uma vez", out.len());
    }
}
