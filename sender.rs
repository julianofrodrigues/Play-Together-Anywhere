[package]
name = "play-together-anywhere"
version = "0.4.0"
description = "Play Together Anywhere"
edition = "2021"
rust-version = "1.77"
license = "MIT"

[lib]
name = "play_together_anywhere_lib"
crate-type = ["staticlib", "cdylib", "rlib"]

[build-dependencies]
tauri-build = { version = "2", features = [] }

[dependencies]
tauri = { version = "2", features = [] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "1"
hex = "0.4"
rand = "0.8"
ed25519-dalek = { version = "2", features = ["rand_core"] }
# Cofre nativo: Windows Credential Manager, macOS Keychain, Secret Service (Linux).
keyring = { version = "3", features = ["windows-native", "apple-native", "sync-secret-service"] }
# Servidor LAN (HTTP + WebSocket) para os controles de celular.
axum = { version = "0.7", default-features = false, features = ["http1", "tokio", "ws", "query"] }
tokio = { version = "1", features = ["net", "time", "sync", "rt", "rt-multi-thread", "macros"] }
futures-util = { version = "0.3", default-features = false, features = ["sink"] }
qrcode = { version = "0.14", default-features = false, features = ["svg"] }
local-ip-address = "0.6"
# Convites entre amigos (v0.3.0): hash do convite, texto do link, cliente WebSocket (LAN) e WebRTC (Internet P2P).
bytes = "1"
sha2 = "0.10"
base64 = "0.22"
tokio-tungstenite = "0.24"
webrtc = "0.14"
# Streaming (v0.4.0): Opus em Rust puro (sem cmake) e H.264 pelo Media Foundation do Windows.
unsafe-libopus = "0.2"

# Gamepad virtual (ViGEmBus) sÃ³ existe no Windows.
[target.'cfg(windows)'.dependencies]
# "unstable_ds4" libera o envio de estado ao DualShock 4 virtual (modo D-Input).
vigem-client = { version = "0.1", features = ["unstable_ds4"] }
windows = { version = "0.61", features = ["Win32_Foundation", "Win32_Graphics_Dxgi", "Win32_Graphics_Dxgi_Common", "Win32_Graphics_Direct3D", "Win32_Graphics_Direct3D11", "Win32_Media_MediaFoundation", "Win32_Media_Audio", "Win32_System_Com", "Win32_System_Com_StructuredStorage", "Win32_System_Variant", "Win32_System_Threading", "Win32_UI_Shell_PropertiesSystem"] }

[profile.release]
panic = "abort"
codegen-units = 1
lto = true
opt-level = "s"
strip = true
