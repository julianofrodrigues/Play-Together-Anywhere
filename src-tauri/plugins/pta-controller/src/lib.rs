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
//! Comandos (chamados pelo frontend, implementados em Kotlin/Swift): `watch`, `start`, `stop`,
//! `oled`, `landscape`. Veja `doc/controle-adaptativo.md`.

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

/// Acesso ao plugin nativo (mantido para chamadas futuras a partir do Rust).
pub struct PtaController<R: Runtime>(#[allow(dead_code)] PluginHandle<R>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("pta-controller")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "ControllerPlugin")?;
            #[cfg(target_os = "ios")]
            let handle = api.register_ios_plugin(init_plugin_pta_controller)?;
            app.manage(PtaController(handle));
            Ok(())
        })
        .build()
}
