// Comandos nativos (Kotlin / Swift) chamados pelo frontend. Cada um vira uma permissão
// `pta-controller:allow-<comando>` (veja permissions/default.toml).
const COMMANDS: &[&str] = &["watch", "start", "stop", "oled", "landscape", "lockscreen", "unlock"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").ios_path("ios").build();
}
