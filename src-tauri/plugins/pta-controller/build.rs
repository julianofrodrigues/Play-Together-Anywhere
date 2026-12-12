// Comandos nativos (Kotlin / Swift) chamados pelo frontend. Cada um vira uma permissão
// `pta-controller:allow-<comando>` (veja permissions/default.toml).
// (v0.5.3) `immersive`: tela cheia do Remote Play.
const COMMANDS: &[&str] = &["watch", "start", "stop", "oled", "landscape", "lockscreen", "unlock", "immersive"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").ios_path("ios").build();
}
