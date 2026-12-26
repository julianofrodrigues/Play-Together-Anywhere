//! Captura do som por WASAPI. Pede ao Windows o formato 48 kHz, estéreo, float de 32 bits; o
//! próprio Windows converte se o dispositivo usar outro (AUTOCONVERTPCM).
//!
//! - **Som do PC inteiro:** loopback do dispositivo de saída padrão (como até a v0.5.8).
//! - (v0.6.0) **Só um app** ou **tudo menos um app:** *process loopback*
//!   (`ActivateAudioInterfaceAsync` com `VAD\Process_Loopback`), que captura a árvore de processos
//!   de um PID (incluindo ou excluindo). Existe no Windows 10 2004 (build 19041) ou mais novo e
//!   não depende de driver. Se o Windows não permitir, a transmissão segue **sem som** e avisa:
//!   voltar sozinha ao som do PC inteiro mandaria justamente o que a pessoa quis esconder (a voz
//!   do Discord, por exemplo).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use windows::core::{implement, Interface, Ref, HRESULT};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eConsole, eRender, ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemAlloc, BLOB, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;

use super::audio_target::{pick_excluded, AudioPlan, ProcEntry};
use super::opus::{CHANNELS, SAMPLE_RATE};

/// `WAVE_FORMAT_IEEE_FLOAT` e `WAVE_FORMAT_PCM` (mmreg.h).
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_PCM: u16 = 1;
/// (v0.6.0) De quanto em quanto tempo a lista de apps excluídos é conferida (app aberto depois,
/// ou reaberto com outro PID).
const EXCLUDE_RECHECK: Duration = Duration::from_secs(2);

fn err(what: &str, e: windows::core::Error) -> String {
    format!("{what}: {} (0x{:08X})", e.message(), e.code().0)
}

/// (v0.6.0) Foto dos processos em execução (nome do executável e pai).
pub fn processes() -> Vec<ProcEntry> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                out.push(ProcEntry { pid: e.th32ProcessID, ppid: e.th32ParentProcessID, exe: String::from_utf16_lossy(&e.szExeFile[..len]) });
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Captura até `stop` ligar, seguindo `plan`. `on_pcm` recebe amostras intercaladas (L R L R…)
/// e é chamada também sem amostras (`&[]`), para o ritmo inserir silêncio no tempo certo.
/// `on_note` recebe o estado do som para o painel (`""` = nada a dizer).
pub fn run(stop: &AtomicBool, plan: AudioPlan, mut on_pcm: impl FnMut(&[f32]), mut on_note: impl FnMut(String)) -> Result<(), String> {
    super::com_init();
    match plan {
        AudioPlan::None => Ok(()),
        AudioPlan::System => {
            on_note(String::new());
            run_system(stop, &mut on_pcm, &mut || true)
        }
        AudioPlan::Include { pid, name } => match process_client(pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE) {
            Ok(c) => {
                on_note(format!("Som: só {name}. Outros sons do PC (Discord, música) ficam só com você."));
                capture(stop, &c, &mut on_pcm, &mut || true)
            }
            Err(e) => {
                on_note(format!(
                    "Transmitindo sem som: o Windows não deixou capturar só o som de {name} ({e}). \
                     Precisa do Windows 10 versão 2004 ou mais novo. Para mandar o som, transmita de novo com \"Som do PC inteiro\"."
                ));
                Ok(())
            }
        },
        AudioPlan::Exclude { apps } => run_exclude(stop, &apps, &mut on_pcm, &mut on_note),
    }
}

/// Tudo menos o primeiro app aberto da lista. Sem nenhum aberto, o som do PC inteiro; a lista é
/// conferida de novo a cada `EXCLUDE_RECHECK` (o Discord aberto depois passa a ser excluído).
fn run_exclude(stop: &AtomicBool, apps: &[String], on_pcm: &mut impl FnMut(&[f32]), on_note: &mut impl FnMut(String)) -> Result<(), String> {
    let mut failures = 0;
    while !stop.load(Ordering::Relaxed) {
        let target = pick_excluded(&processes(), apps);
        let mut last_check = Instant::now();
        // Troca de alvo: a captura atual termina e o laço abre a nova.
        let mut same_target = || {
            if last_check.elapsed() < EXCLUDE_RECHECK {
                return true;
            }
            last_check = Instant::now();
            pick_excluded(&processes(), apps) == target
        };
        let r = match &target {
            None => {
                on_note(format!("Som do PC inteiro ({} não está aberto).", apps.join(", ")));
                run_system(stop, on_pcm, &mut same_target)
            }
            Some((pid, name)) => match process_client(*pid, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE) {
                Ok(c) => {
                    on_note(format!("Som do PC sem {name}: quem assiste não ouve esse app."));
                    capture(stop, &c, on_pcm, &mut same_target)
                }
                Err(e) => {
                    on_note(format!(
                        "Transmitindo sem som: o Windows não deixou tirar {name} do som ({e}). \
                         Precisa do Windows 10 versão 2004 ou mais novo."
                    ));
                    return Ok(());
                }
            },
        };
        if let Err(e) = r {
            failures += 1;
            if failures > 20 {
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    Ok(())
}

/// Loopback do dispositivo padrão. Se o dispositivo mudar (fone conectado), reabre sozinho.
fn run_system(stop: &AtomicBool, on_pcm: &mut impl FnMut(&[f32]), keep: &mut dyn FnMut() -> bool) -> Result<(), String> {
    let mut failures = 0;
    while !stop.load(Ordering::Relaxed) {
        let r = unsafe { system_client() }.and_then(|c| capture(stop, &c, on_pcm, keep));
        match r {
            // Parou de propósito, ou `keep` pediu para trocar de alvo.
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

/// Cliente de áudio pronto para capturar, com o evento de "há som" (só no process loopback).
struct Client {
    client: std::mem::ManuallyDrop<IAudioClient>,
    event: Option<HANDLE>,
    /// O formato aceito foi PCM de 16 bits (convertido para float aqui).
    pcm16: bool,
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            // O cliente sai antes do evento: o Windows não sinaliza um evento já fechado.
            std::mem::ManuallyDrop::drop(&mut self.client);
            if let Some(ev) = self.event.take() {
                let _ = CloseHandle(ev);
            }
        }
    }
}

fn format(float: bool) -> WAVEFORMATEX {
    let bits: u16 = if float { 32 } else { 16 };
    let block = CHANNELS as u16 * bits / 8;
    WAVEFORMATEX {
        wFormatTag: if float { WAVE_FORMAT_IEEE_FLOAT } else { WAVE_FORMAT_PCM },
        nChannels: CHANNELS as u16,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * block as u32,
        nBlockAlign: block,
        wBitsPerSample: bits,
        cbSize: 0,
    }
}

unsafe fn system_client() -> Result<Client, String> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| err("Áudio indisponível", e))?;
    let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|e| err("Nenhuma saída de som", e))?;
    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(|e| err("Saída de som", e))?;
    // Buffer de 20 ms (em unidades de 100 ns).
    client
        .Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            200_000,
            0,
            &format(true),
            None,
        )
        .map_err(|e| err("Captura do som do sistema", e))?;
    Ok(Client { client: std::mem::ManuallyDrop::new(client), event: None, pcm16: false })
}

/// Avisa quando `ActivateAudioInterfaceAsync` terminar. O Windows exige um objeto "ágil" (pode
/// ser chamado de qualquer thread); o `#[implement]` do windows-rs já faz isso (IAgileObject e o
/// marshaler livre de threads).
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(std::sync::mpsc::SyncSender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _op: Ref<'_, IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.try_send(());
        Ok(())
    }
}

/// (v0.6.0) Cliente de process loopback para a árvore de `pid`.
fn process_client(pid: u32, mode: PROCESS_LOOPBACK_MODE) -> Result<Client, String> {
    unsafe {
        let params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: mode },
            },
        };
        // Os parâmetros vão num bloco do heap do COM, e NÃO na pilha: o Windows libera o
        // `pBlobData` da ativação (como num `PropVariantClear`). Com os parâmetros na pilha, o
        // `cargo test` parava com STATUS_HEAP_CORRUPTION logo depois da ativação. O bloco nunca é
        // liberado aqui (liberar de novo seria uma liberação dupla); se alguma versão do Windows
        // não o liberar, sobram 12 bytes por transmissão.
        let size = std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>();
        let blob = CoTaskMemAlloc(size) as *mut u8;
        if blob.is_null() {
            return Err("Captura por app: sem memória".into());
        }
        std::ptr::copy_nonoverlapping(&params as *const _ as *const u8, blob, size);
        let mut pv = PROPVARIANT::default();
        {
            let inner = &mut *pv.Anonymous.Anonymous;
            inner.vt = VT_BLOB;
            inner.Anonymous.blob = BLOB { cbSize: size as u32, pBlobData: blob };
        }
        let (tx, rx) = sync_channel(1);
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&pv), &handler)
            .map_err(|e| err("Captura por app", e))?;
        rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "o Windows não respondeu a tempo".to_string())?;
        let mut hr = HRESULT(0);
        let mut unk = None;
        op.GetActivateResult(&mut hr, &mut unk).map_err(|e| err("Captura por app", e))?;
        hr.ok().map_err(|e| err("Captura por app", e))?;
        let client: IAudioClient = unk.ok_or("o Windows não entregou o cliente de áudio")?.cast().map_err(|e| err("Captura por app", e))?;
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
        // Float de 32 bits primeiro; se o Windows recusar neste modo, PCM de 16 bits.
        let mut pcm16 = false;
        if client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &format(true), None).is_err() {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &format(false), None).map_err(|e| err("Formato do som do app", e))?;
            pcm16 = true;
        }
        let ev = CreateEventW(None, false, false, None).map_err(|e| err("Evento de áudio", e))?;
        let c = Client { client: std::mem::ManuallyDrop::new(client), event: Some(ev), pcm16 };
        c.client.SetEventHandle(ev).map_err(|e| err("Evento de áudio", e))?;
        Ok(c)
    }
}

/// Lê o som até `stop` ligar ou `keep` devolver `false` (troca de alvo).
fn capture(stop: &AtomicBool, c: &Client, on_pcm: &mut impl FnMut(&[f32]), keep: &mut dyn FnMut() -> bool) -> Result<(), String> {
    unsafe {
        let cap: IAudioCaptureClient = c.client.GetService().map_err(|e| err("Captura do som", e))?;
        c.client.Start().map_err(|e| err("Captura do som", e))?;
        let silence = vec![0f32; 4800 * CHANNELS];
        let mut conv: Vec<f32> = Vec::new();
        while !stop.load(Ordering::Relaxed) && keep() {
            match c.event {
                Some(ev) => {
                    let _ = WaitForSingleObject(ev, 10) == WAIT_OBJECT_0;
                }
                None => std::thread::sleep(Duration::from_millis(3)),
            }
            loop {
                let n = cap.GetNextPacketSize().map_err(|e| err("Som", e))?;
                if n == 0 {
                    break;
                }
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None).map_err(|e| err("Som", e))?;
                let count = frames as usize * CHANNELS;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    let mut left = count;
                    while left > 0 {
                        let k = left.min(silence.len());
                        on_pcm(&silence[..k]);
                        left -= k;
                    }
                } else if c.pcm16 {
                    conv.clear();
                    conv.extend(std::slice::from_raw_parts(data as *const i16, count).iter().map(|&s| f32::from(s) / 32768.0));
                    on_pcm(&conv);
                } else {
                    on_pcm(std::slice::from_raw_parts(data as *const f32, count));
                }
                cap.ReleaseBuffer(frames).map_err(|e| err("Som", e))?;
            }
            // Sem som tocando, o loopback não entrega nada: avisa mesmo assim,
            // para o ritmo inserir silêncio no tempo certo.
            on_pcm(&[]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::audio_target::find_app;

    #[test]
    fn the_process_snapshot_sees_this_test_and_its_parent_chain() {
        let procs = processes();
        let me = std::process::id();
        let entry = procs.iter().find(|p| p.pid == me).expect("o próprio processo está na foto");
        assert!(entry.exe.to_ascii_lowercase().ends_with(".exe"), "{}", entry.exe);
        assert_eq!(find_app(&procs, &entry.exe).is_some(), true);
    }

    /// O process loopback abre para este processo (incluir e excluir) e entrega o ritmo do
    /// silêncio. Num Windows anterior ao 2004 a abertura falha: o teste só registra.
    #[test]
    fn process_loopback_opens_for_this_process() {
        super::super::com_init();
        // O próprio teste e o processo que o abriu (como o app faria com o jogo ou o Discord).
        let me = std::process::id();
        let parent = processes().into_iter().find(|p| p.pid == me).map(|p| p.ppid).filter(|&p| p != 0).unwrap_or(me);
        for (target, mode) in [
            (me, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
            (parent, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
            (parent, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE),
        ] {
            match process_client(target, mode) {
                Ok(c) => {
                    let stop = AtomicBool::new(false);
                    let mut calls = 0;
                    let started = Instant::now();
                    let r = capture(&stop, &c, &mut |_| calls += 1, &mut || started.elapsed() < Duration::from_millis(300));
                    assert!(r.is_ok(), "{r:?}");
                    assert!(calls > 5, "o ritmo do silêncio precisa continuar: {calls}");
                }
                Err(e) => eprintln!("process loopback indisponível neste Windows: {e}"),
            }
        }
    }

    #[test]
    fn a_plan_without_sound_returns_at_once() {
        let stop = AtomicBool::new(false);
        assert!(run(&stop, AudioPlan::None, |_| {}, |_| {}).is_ok());
    }
}
