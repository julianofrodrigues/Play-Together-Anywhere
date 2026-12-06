//! Captura do som do sistema (o que sai nas caixas ou no fone) por WASAPI em
//! modo loopback. Pede ao Windows o formato 48 kHz, estéreo, float de 32 bits;
//! o próprio Windows converte se o dispositivo usar outro (AUTOCONVERTPCM).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// `WAVE_FORMAT_IEEE_FLOAT` (mmreg.h).
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

use super::opus::{CHANNELS, SAMPLE_RATE};

fn err(what: &str, e: windows::core::Error) -> String {
    format!("{what}: {} (0x{:08X})", e.message(), e.code().0)
}

/// Captura até `stop` ligar. `on_pcm` recebe amostras intercaladas (L R L R…).
/// Se o dispositivo padrão mudar (fone conectado, por exemplo), reabre sozinho.
pub fn run(stop: &AtomicBool, mut on_pcm: impl FnMut(&[f32])) -> Result<(), String> {
    super::com_init();
    let mut failures = 0;
    while !stop.load(Ordering::Relaxed) {
        match capture_once(stop, &mut on_pcm) {
            Ok(()) => return Ok(()),
            Err(e) => {
                failures += 1;
                if failures > 20 {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    Ok(())
}

fn capture_once(stop: &AtomicBool, on_pcm: &mut impl FnMut(&[f32])) -> Result<(), String> {
    unsafe {
        let en: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| err("Áudio indisponível", e))?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|e| err("Nenhuma saída de som", e))?;
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(|e| err("Saída de som", e))?;
        let block = (CHANNELS * 4) as u16;
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * block as u32,
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // Buffer de 20 ms (em unidades de 100 ns).
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                200_000,
                0,
                &fmt,
                None,
            )
            .map_err(|e| err("Captura do som do sistema", e))?;
        let cap: IAudioCaptureClient = client.GetService().map_err(|e| err("Captura do som do sistema", e))?;
        client.Start().map_err(|e| err("Captura do som do sistema", e))?;
        let silence = vec![0f32; 4800 * CHANNELS];
        let result = (|| {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(3));
                loop {
                    let n = cap.GetNextPacketSize().map_err(|e| err("Som do sistema", e))?;
                    if n == 0 {
                        break;
                    }
                    let mut data: *mut u8 = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None).map_err(|e| err("Som do sistema", e))?;
                    let count = frames as usize * CHANNELS;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        let mut left = count;
                        while left > 0 {
                            let k = left.min(silence.len());
                            on_pcm(&silence[..k]);
                            left -= k;
                        }
                    } else {
                        on_pcm(std::slice::from_raw_parts(data as *const f32, count));
                    }
                    cap.ReleaseBuffer(frames).map_err(|e| err("Som do sistema", e))?;
                }
                // Sem som tocando, o loopback não entrega nada: avisa mesmo assim,
                // para o ritmo inserir silêncio no tempo certo.
                on_pcm(&[]);
            }
            Ok(())
        })();
        let _ = client.Stop();
        result
    }
}
