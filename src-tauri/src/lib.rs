mod controllers;
mod gamepad;
mod identity;
mod protocol;
mod server;

use std::sync::Arc;

use controllers::Hub;
use identity::{IdentityService, OsVault};
use server::LocalServer;
use tauri::{Emitter, Manager};

/// Evento enviado ao frontend sempre que os slots ou o pareamento mudam.
pub const CONTROLLERS_EVENT: &str = "controllers-changed";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let hub = Arc::new(Hub::new(gamepad::default_backend()));

    tauri::Builder::default()
        .manage(IdentityService::new(Box::new(OsVault)))
        .manage(LocalServer::start(hub.clone()))
        .manage(hub)
        .setup(|app| {
            let handle = app.handle().clone();
            app.state::<Arc<Hub>>().set_listener(move |snapshot| {
                let _ = handle.emit(CONTROLLERS_EVENT, snapshot);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            identity::get_identity,
            identity::create_identity,
            server::server_status,
            server::pairing_start,
            server::pairing_stop,
            controllers::controllers_snapshot,
            controllers::controller_disconnect,
            controllers::controller_move,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao executar o Play Together Anywhere");
}
