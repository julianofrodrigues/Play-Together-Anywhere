//! Plugin do Play Together Anywhere para o celular (v0.5.2).
//!
//! - **Manete física:** o código nativo detecta manetes Bluetooth e USB-C/OTG em tempo real
//!   (Android `InputManager`, iOS `GameController`), informa a interface (nome, bateria, conexão)
//!   e entrega o estado dos botões **direto ao Rust**, por JNI (Android) ou FFI (iOS). Esse
//!   caminho não depende da WebView, que o sistema pausa com o app em segundo plano.
//! - **Tela bloqueada:** no Android, um Foreground Service com WakeLock parcial e notificação
//!   "Controle Ativo - Play Together Anywhere" mantém o processo, a rede e a sessão vivos.
//! - **Modo Economia OLED:** brilho mínimo e tela sempre ligada (a tela preta e o bloqueio contra
//!   toques ficam na interface).
//!
//! - **(v0.5.5) Captura de tela e áudio interno:** Android `MediaProjection` +
//!   `AudioPlaybackCapture` + `MediaCodec` (H.264 por hardware) num Foreground Service; iOS
//!   `ReplayKit` Broadcast Upload Extension. A mídia codificada vai ao Rust por JNI
//!   (`ScreenBridge`) ou por um soquete local (iOS), e sai pelo mesmo WebRTC do Desktop.
//! - **(v0.5.5) Toques:** o executor nativo (Android: `TouchInjectorService`, um serviço de
//!   Acessibilidade) toca a tela por ordem do mouse do PC ou dos controles do Hub.
//!
//! Comandos (chamados pelo frontend, implementados em Kotlin/Swift): `watch`, `start`, `stop`,
//! `oled`, `landscape`, `lockscreen`, `unlock`, `immersive`, `capture`, `touch`, `access`. Veja `doc/controle-adaptativo.md` e `doc/mobile-host.md`.

#![cfg(mobile)]

use std::sync::{Arc, RwLock};

use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Runtime};

#[cfg(target_os = "android")]
const PLUGIN_IDENTIFIER: &str = "app.tauri.ptacontroller";

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_pta_controller);

/// Estado cru da manete (convenção em `src-tauri/src/native_pad.rs`: Y positivo = para baixo).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NativePad {
    pub connected: bool,
    pub buttons: u16,
    pub lt: f32,
    pub rt: f32,
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
}

type Sink = Arc<dyn Fn(NativePad) + Send + Sync>;

static SINK: RwLock<Option<Sink>> = RwLock::new(None);

/// Define quem recebe o estado da manete física. Chamado uma vez pelo app no `setup`.
pub fn set_input_sink(f: impl Fn(NativePad) + Send + Sync + 'static) {
    *SINK.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(f));
}

fn deliver(pad: NativePad) {
    let sink = SINK.read().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(sink) = sink {
        sink(pad);
    }
}

/// Android: `app.tauri.ptacontroller.PadBridge.nativeInput(...)` (método estático Kotlin).
/// Só tipos primitivos: não precisa do crate `jni`.
#[cfg(target_os = "android")]
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_app_tauri_ptacontroller_PadBridge_nativeInput(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    connected: u8,
    buttons: i32,
    lt: f32,
    rt: f32,
    lx: f32,
    ly: f32,
    rx: f32,
    ry: f32,
) {
    // Um panic não pode atravessar a fronteira JNI.
    let _ = std::panic::catch_unwind(|| {
        deliver(NativePad { connected: connected != 0, buttons: buttons as u16, lt, rt, lx, ly, rx, ry })
    });
}

/// iOS: chamado pelo Swift com `@_silgen_name("pta_controller_native_input")`.
#[cfg(target_os = "ios")]
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn pta_controller_native_input(
    connected: bool,
    buttons: u16,
    lt: f32,
    rt: f32,
    lx: f32,
    ly: f32,
    rx: f32,
    ry: f32,
) {
    let _ = std::panic::catch_unwind(|| deliver(NativePad { connected, buttons, lt, rt, lx, ly, rx, ry }));
}

// ---------------------------------------------------------------------------
// (v0.5.5) Captura de tela e áudio interno (Android: MediaProjection + MediaCodec)
// ---------------------------------------------------------------------------
//
// O Kotlin captura e codifica; o Rust (`stream/ingest.rs`, no app) recebe e manda pelo WebRTC.
// O plugin não conhece o app (o app depende do plugin): `set_media_sink` liga os dois.

/// Quem recebe a mídia codificada e entrega o pedido de controle (veja `stream/ingest.rs`).
#[derive(Clone)]
pub struct MediaSink {
    /// Um quadro H.264 em Annex B: dados, `pts` em microssegundos, quadro-chave.
    pub video: Arc<dyn Fn(&[u8], i64, bool) + Send + Sync>,
    /// PCM s16le estéreo 48 kHz.
    pub audio: Arc<dyn Fn(&[u8]) + Send + Sync>,
    /// Tamanho da imagem codificada.
    pub info: Arc<dyn Fn(u32, u32) + Send + Sync>,
    /// A captura terminou por conta do sistema (permissão retirada, serviço encerrado).
    pub failed: Arc<dyn Fn(&str) + Send + Sync>,
    /// Estado pedido ao codificador (`ingest::pack_control`).
    pub control: Arc<dyn Fn() -> i64 + Send + Sync>,
}

static MEDIA: RwLock<Option<MediaSink>> = RwLock::new(None);

/// Liga a captura nativa ao resto do app. Chamado uma vez no `setup`.
pub fn set_media_sink(sink: MediaSink) {
    *MEDIA.write().unwrap_or_else(|p| p.into_inner()) = Some(sink);
}

fn media() -> Option<MediaSink> {
    MEDIA.read().unwrap_or_else(|p| p.into_inner()).clone()
}

#[cfg(target_os = "android")]
mod jni_media {
    use super::media;
    use jni::objects::{JByteArray, JClass, JString};
    use jni::sys::{jboolean, jint, jlong};
    use jni::JNIEnv;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    /// `ScreenBridge.nativeVideo(data, ptsUs, key)`. Um panic não pode atravessar a fronteira JNI.
    #[no_mangle]
    pub extern "system" fn Java_app_tauri_ptacontroller_ScreenBridge_nativeVideo(
        env: JNIEnv,
        _class: JClass,
        data: JByteArray,
        pts_us: jlong,
        key: jboolean,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if let (Some(m), Ok(bytes)) = (media(), env.convert_byte_array(&data)) {
                (m.video)(&bytes, pts_us, key != 0);
            }
        }));
    }

    /// `ScreenBridge.nativeAudio(data)`: PCM s16le estéreo 48 kHz.
    #[no_mangle]
    pub extern "system" fn Java_app_tauri_ptacontroller_ScreenBridge_nativeAudio(env: JNIEnv, _class: JClass, data: JByteArray) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if let (Some(m), Ok(bytes)) = (media(), env.convert_byte_array(&data)) {
                (m.audio)(&bytes);
            }
        }));
    }

    /// `ScreenBridge.nativeInfo(width, height)`.
    #[no_mangle]
    pub extern "system" fn Java_app_tauri_ptacontroller_ScreenBridge_nativeInfo(_env: JNIEnv, _class: JClass, width: jint, height: jint) {
        let _ = catch_unwind(|| {
            if let Some(m) = media() {
                (m.info)(width.max(0) as u32, height.max(0) as u32);
            }
        });
    }

    /// `ScreenBridge.nativeFailed(reason)`.
    #[no_mangle]
    pub extern "system" fn Java_app_tauri_ptacontroller_ScreenBridge_nativeFailed(mut env: JNIEnv, _class: JClass, reason: JString) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let text = env.get_string(&reason).map(String::from).unwrap_or_default();
            if let Some(m) = media() {
                (m.failed)(&text);
            }
        }));
    }

    /// `ScreenBridge.nativeControl()`: estado empacotado por `ingest::pack_control` (0 = parar).
    #[no_mangle]
    pub extern "system" fn Java_app_tauri_ptacontroller_ScreenBridge_nativeControl(_env: JNIEnv, _class: JClass) -> jlong {
        catch_unwind(|| media().map_or(0, |m| (m.control)())).unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// (v0.5.5) Toques: mouse do PC e controles do Hub viram toques nesta tela
// ---------------------------------------------------------------------------

/// Um toque validado pelo app (`stream/touch.rs`). `x` e `y` são frações da tela (0 a 1).
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct TouchPoint {
    pub id: u8,
    /// 0 = toca, 1 = move, 2 = solta, 3 = cancela.
    pub action: u8,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}

static TOUCH_TX: std::sync::Mutex<Option<std::sync::mpsc::Sender<Vec<TouchPoint>>>> = std::sync::Mutex::new(None);
/// Toques aceitos pelo executor nativo e o último erro dele.
static TOUCH_STATUS: std::sync::Mutex<(u64, Option<String>)> = std::sync::Mutex::new((0, None));

/// (Diagnóstico) Quantos toques o executor nativo aceitou e o último erro (por exemplo,
/// "o serviço de Acessibilidade não está ligado").
pub fn touch_status() -> (u64, Option<String>) {
    TOUCH_STATUS.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Envia toques ao executor nativo, sem bloquear quem chama (a conversa com o Kotlin acontece
/// numa thread própria). Sem executor ou antes do `setup`, os toques são descartados.
pub fn inject_touch(points: Vec<TouchPoint>) {
    if let Some(tx) = TOUCH_TX.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        let _ = tx.send(points);
    }
}

/// Junta o que se acumulou enquanto o Kotlin trabalhava e descarta `move` já superados por outro
/// `move` do mesmo dedo logo depois (só a última posição importa).
fn coalesce(batch: Vec<TouchPoint>) -> Vec<TouchPoint> {
    let mut out: Vec<TouchPoint> = Vec::with_capacity(batch.len());
    for p in batch {
        if let Some(last) = out.last() {
            if last.id == p.id && last.action == 1 && p.action == 1 {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

fn spawn_touch_thread<R: Runtime>(handle: Arc<PluginHandle<R>>) {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<TouchPoint>>();
    *TOUCH_TX.lock().unwrap_or_else(|p| p.into_inner()) = Some(tx);
    let _ = std::thread::Builder::new().name("pta-touch".into()).spawn(move || {
        while let Ok(mut batch) = rx.recv() {
            while let Ok(more) = rx.try_recv() {
                batch.extend(more);
            }
            let batch = coalesce(batch);
            let n = batch.len() as u64;
            let payload = serde_json::json!({ "events": batch });
            let result = handle.run_mobile_plugin::<serde_json::Value>("touch", payload);
            let mut st = TOUCH_STATUS.lock().unwrap_or_else(|p| p.into_inner());
            match result {
                Ok(_) => {
                    st.0 += n;
                    st.1 = None;
                }
                // Ex.: serviço de Acessibilidade desligado. Fica visível em `touch_status`.
                Err(e) => st.1 = Some(e.to_string()),
            }
        }
    });
}

/// Acesso ao plugin nativo (mantido para chamadas futuras a partir do Rust).
pub struct PtaController<R: Runtime>(#[allow(dead_code)] Arc<PluginHandle<R>>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("pta-controller")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "ControllerPlugin")?;
            #[cfg(target_os = "ios")]
            let handle = api.register_ios_plugin(init_plugin_pta_controller)?;
            let handle = Arc::new(handle);
            spawn_touch_thread(handle.clone());
            app.manage(PtaController(handle));
            Ok(())
        })
        .build()
}
