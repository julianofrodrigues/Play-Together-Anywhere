//! Codificador Opus (48 kHz, estéreo) para o áudio da transmissão.
//!
//! Usa `unsafe-libopus`, a libopus oficial traduzida para Rust: não precisa de
//! compilador C nem de cmake para gerar o app.

use unsafe_libopus::{
    opus_encode_float, opus_encoder_create, opus_encoder_ctl, opus_encoder_destroy, OpusEncoder as RawEncoder,
    OPUS_APPLICATION_AUDIO, OPUS_OK, OPUS_SET_BITRATE_REQUEST, OPUS_SET_COMPLEXITY_REQUEST, OPUS_SET_DTX_REQUEST,
    OPUS_SET_INBAND_FEC_REQUEST, OPUS_SET_PACKET_LOSS_PERC_REQUEST,
};

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
/// 10 ms por pacote: menos atraso que os 20 ms usuais, com custo pequeno de banda.
pub const FRAME_SAMPLES: usize = 480;
pub const FRAME_MS: u64 = 10;
/// Maior pacote Opus possível para 10 ms (o limite do formato é 1275 bytes por quadro).
pub const MAX_PACKET: usize = 1500;

pub struct OpusEncoder {
    st: *mut RawEncoder,
}

// O estado é usado só por uma thread por vez (a da captura de áudio).
unsafe impl Send for OpusEncoder {}

impl OpusEncoder {
    pub fn new(bitrate: i32) -> Result<Self, String> {
        let mut err = 0i32;
        let st = unsafe { opus_encoder_create(SAMPLE_RATE as i32, CHANNELS as i32, OPUS_APPLICATION_AUDIO, &mut err) };
        if st.is_null() || err != OPUS_OK {
            return Err(format!("Falha ao iniciar o codificador Opus ({err})."));
        }
        let enc = Self { st };
        unsafe {
            opus_encoder_ctl!(enc.st, OPUS_SET_BITRATE_REQUEST, bitrate);
            opus_encoder_ctl!(enc.st, OPUS_SET_COMPLEXITY_REQUEST, 5i32);
            // Correção de perdas dentro do próprio pacote e silêncio quase sem banda.
            opus_encoder_ctl!(enc.st, OPUS_SET_INBAND_FEC_REQUEST, 1i32);
            opus_encoder_ctl!(enc.st, OPUS_SET_PACKET_LOSS_PERC_REQUEST, 5i32);
            opus_encoder_ctl!(enc.st, OPUS_SET_DTX_REQUEST, 1i32);
        }
        Ok(enc)
    }

    /// Codifica 10 ms de áudio (480 amostras por canal, intercaladas L R L R…).
    pub fn encode(&mut self, pcm: &[f32], out: &mut [u8]) -> Result<usize, String> {
        if pcm.len() != FRAME_SAMPLES * CHANNELS {
            return Err("Quadro de áudio com tamanho errado.".into());
        }
        let n = unsafe {
            opus_encode_float(self.st, pcm.as_ptr(), FRAME_SAMPLES as i32, out.as_mut_ptr(), out.len().min(i32::MAX as usize) as i32)
        };
        if n < 0 {
            Err(format!("Falha ao codificar o áudio ({n})."))
        } else {
            Ok(n as usize)
        }
    }
}

impl Drop for OpusEncoder {
    fn drop(&mut self) {
        unsafe { opus_encoder_destroy(self.st) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unsafe_libopus::{opus_decode_float, opus_decoder_create, opus_decoder_destroy};

    #[test]
    fn encodes_a_tone_that_decodes_back_to_10ms() {
        let mut enc = OpusEncoder::new(128_000).unwrap();
        let mut err = 0;
        let dec = unsafe { opus_decoder_create(48_000, 2, &mut err) };
        assert!(!dec.is_null() && err == OPUS_OK);

        let mut pcm = vec![0f32; FRAME_SAMPLES * CHANNELS];
        let mut packet = [0u8; MAX_PACKET];
        let mut decoded = vec![0f32; FRAME_SAMPLES * CHANNELS];
        let mut energy = 0f32;
        for frame in 0..20 {
            for i in 0..FRAME_SAMPLES {
                let t = (frame * FRAME_SAMPLES + i) as f32 / 48_000.0;
                let s = (t * 440.0 * std::f32::consts::TAU).sin() * 0.5;
                pcm[2 * i] = s;
                pcm[2 * i + 1] = s;
            }
            let n = enc.encode(&pcm, &mut packet).unwrap();
            assert!(n > 0 && n <= MAX_PACKET);
            let got = unsafe { opus_decode_float(dec, packet.as_ptr(), n as i32, decoded.as_mut_ptr(), FRAME_SAMPLES as i32, 0) };
            assert_eq!(got, FRAME_SAMPLES as i32);
            if frame > 5 {
                energy += decoded.iter().map(|s| s * s).sum::<f32>();
            }
        }
        // O tom passou pelo codificador (não virou silêncio).
        assert!(energy > 100.0, "energia {energy}");
        unsafe { opus_decoder_destroy(dec) };
    }

    #[test]
    fn wrong_frame_size_is_an_error() {
        let mut enc = OpusEncoder::new(64_000).unwrap();
        assert!(enc.encode(&[0.0; 10], &mut [0u8; MAX_PACKET]).is_err());
    }
}
