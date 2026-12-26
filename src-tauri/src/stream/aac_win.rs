//! (v0.6.0) Codificador AAC-LC do Media Foundation, só para a rota MSE da TV (`mse.rs`).
//!
//! Os navegadores de TV mais antigos tocam MP4 com AAC, mas muitos não aceitam Opus dentro de MP4.
//! O codificador AAC faz parte do Windows (o mesmo conjunto de componentes de mídia do H.264) e só
//! é aberto enquanto existe uma TV nessa rota. Entrada: PCM de 16 bits, 48 kHz, estéreo. Saída:
//! quadros AAC crus de 1024 amostras (sem ADTS), que o `fmp4.rs` guarda no MP4.

use std::mem::ManuallyDrop;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// Taxa de saída. O codificador do Windows só aceita 12, 16, 20 e 24 kB/s (96 a 192 kbit/s).
pub const AAC_BYTES_PER_SECOND: u32 = 20_000;

fn err(what: &str, e: windows::core::Error) -> String {
    format!("{what}: {} (0x{:08X})", e.message(), e.code().0)
}

pub struct AacEncoder {
    mft: IMFTransform,
    out_size: u32,
    /// Instante (em unidades de 100 ns) da próxima amostra de entrada.
    time: i64,
}

impl AacEncoder {
    pub fn new() -> Result<Self, String> {
        super::com_init();
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| err("Media Foundation indisponível", e))?;
            match Self::open() {
                Ok(enc) => Ok(enc),
                Err(e) => {
                    let _ = MFShutdown();
                    Err(e)
                }
            }
        }
    }

    unsafe fn open() -> Result<Self, String> {
        let mft: IMFTransform = CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| err("O Windows não tem codificador AAC", e))?;

        // Saída: o tipo AAC que o codificador oferece com 48 kHz, estéreo, quadros crus e a nossa taxa.
        let mut chosen: Option<IMFMediaType> = None;
        let mut i = 0;
        while let Ok(t) = mft.GetOutputAvailableType(0, i) {
            i += 1;
            let rate = t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0);
            let ch = t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0);
            let bps = t.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap_or(0);
            let payload = t.GetUINT32(&MF_MT_AAC_PAYLOAD_TYPE).unwrap_or(0);
            if rate == 48_000 && ch == 2 && bps == AAC_BYTES_PER_SECOND && payload == 0 {
                chosen = Some(t);
                break;
            }
        }
        let out = match chosen {
            Some(t) => t,
            None => {
                let t = MFCreateMediaType().map_err(|e| err("Tipo de mídia", e))?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(|e| err("Tipo de mídia", e))?;
                t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).map_err(|e| err("Tipo de mídia", e))?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000).map_err(|e| err("Tipo de mídia", e))?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(|e| err("Tipo de mídia", e))?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(|e| err("Tipo de mídia", e))?;
                t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND).map_err(|e| err("Tipo de mídia", e))?;
                t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0).map_err(|e| err("Tipo de mídia", e))?;
                t.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29).map_err(|e| err("Tipo de mídia", e))?;
                t
            }
        };
        mft.SetOutputType(0, &out, 0).map_err(|e| err("Formato AAC recusado", e))?;

        let inp = MFCreateMediaType().map_err(|e| err("Tipo de mídia", e))?;
        inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 48_000 * 4).map_err(|e| err("Tipo de mídia", e))?;
        mft.SetInputType(0, &inp, 0).map_err(|e| err("PCM recusado pelo codificador AAC", e))?;

        let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
        let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        let info = mft.GetOutputStreamInfo(0).map_err(|e| err("Saída do codificador AAC", e))?;
        Ok(Self { mft, out_size: info.cbSize.max(4096), time: 0 })
    }

    /// Codifica `pcm` (L R L R… em 16 bits) e devolve os quadros AAC que ficaram prontos.
    /// O codificador guarda o resto para a próxima chamada.
    pub fn encode(&mut self, pcm: &[i16]) -> Result<Vec<Vec<u8>>, String> {
        let mut frames = Vec::new();
        if pcm.is_empty() {
            return Ok(frames);
        }
        unsafe {
            let len = (pcm.len() * 2) as u32;
            let buf = MFCreateMemoryBuffer(len).map_err(|e| err("Memória", e))?;
            let mut p: *mut u8 = std::ptr::null_mut();
            buf.Lock(&mut p, None, None).map_err(|e| err("Memória", e))?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr() as *const u8, p, len as usize);
            buf.Unlock().map_err(|e| err("Memória", e))?;
            buf.SetCurrentLength(len).map_err(|e| err("Memória", e))?;
            let s = MFCreateSample().map_err(|e| err("Memória", e))?;
            s.AddBuffer(&buf).map_err(|e| err("Memória", e))?;
            let dur = (pcm.len() as i64 / 2) * 10_000_000 / 48_000;
            s.SetSampleTime(self.time).map_err(|e| err("Memória", e))?;
            s.SetSampleDuration(dur).map_err(|e| err("Memória", e))?;
            self.time += dur;
            self.mft.ProcessInput(0, &s, 0).map_err(|e| err("Falha ao codificar o áudio", e))?;
            while let Some(f) = self.pull()? {
                frames.push(f);
            }
        }
        Ok(frames)
    }

    unsafe fn pull(&mut self) -> Result<Option<Vec<u8>>, String> {
        let buf = MFCreateMemoryBuffer(self.out_size).map_err(|e| err("Memória", e))?;
        let s = MFCreateSample().map_err(|e| err("Memória", e))?;
        s.AddBuffer(&buf).map_err(|e| err("Memória", e))?;
        let mut out = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(Some(s)),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0u32;
        let r = self.mft.ProcessOutput(0, &mut out, &mut status);
        let sample = ManuallyDrop::take(&mut out[0].pSample);
        drop(ManuallyDrop::take(&mut out[0].pEvents));
        match r {
            Ok(()) => {}
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
            Err(e) => return Err(err("Falha ao codificar o áudio", e)),
        }
        let Some(sample) = sample else { return Ok(None) };
        let b = sample.ConvertToContiguousBuffer().map_err(|e| err("Saída do codificador AAC", e))?;
        let mut p: *mut u8 = std::ptr::null_mut();
        let mut len = 0u32;
        b.Lock(&mut p, None, Some(&mut len)).map_err(|e| err("Saída do codificador AAC", e))?;
        let data = std::slice::from_raw_parts(p, len as usize).to_vec();
        let _ = b.Unlock();
        Ok((!data.is_empty()).then_some(data))
    }
}

impl Drop for AacEncoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            let _ = MFShutdown();
        }
    }
}

/// Converte PCM float (-1 a 1) em 16 bits, com saturação.
pub fn f32_to_i16(pcm: &[f32], out: &mut Vec<i16>) {
    out.extend(pcm.iter().map(|&s| (s.clamp(-1.0, 1.0) * 32767.0) as i16));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_sine_wave_into_aac_frames() {
        let mut enc = match AacEncoder::new() {
            Ok(e) => e,
            Err(e) => {
                eprintln!("sem codificador AAC neste Windows, teste ignorado: {e}");
                return;
            }
        };
        let mut pcm = Vec::new();
        for n in 0..48_000 {
            let s = ((n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5 * 32767.0) as i16;
            pcm.push(s);
            pcm.push(s);
        }
        let mut frames = Vec::new();
        for chunk in pcm.chunks(960) {
            frames.extend(enc.encode(chunk).unwrap());
        }
        // 1 s de áudio = ~46,9 quadros de 1024 amostras (o primeiro pode atrasar um pouco).
        assert!((40..=50).contains(&frames.len()), "quadros AAC: {}", frames.len());
        assert!(frames.iter().all(|f| f.len() > 20 && f.len() < 1500), "tamanhos fora do esperado");
        // 160 kbit/s = 20 kB/s: o total fica perto disso.
        let total: usize = frames.iter().map(Vec::len).sum();
        assert!((10_000..=30_000).contains(&total), "{total} bytes");
    }

    #[test]
    fn float_samples_are_saturated_to_16_bits() {
        let mut out = Vec::new();
        f32_to_i16(&[0.0, 1.0, -1.0, 2.0, -3.0, 0.5], &mut out);
        assert_eq!(out, vec![0, 32767, -32767, 32767, -32767, 16383]);
    }
}
