// Comandos nativos (Kotlin / Swift) chamados pelo frontend. Cada um vira uma permissão
// `pta-controller:allow-<comando>` (veja permissions/default.toml).
// (v0.5.3) `immersive`: tela cheia do Remote Play.
// (v0.5.5) `capture`: captura de tela e áudio interno (MediaProjection / ReplayKit).
//          `touch`: executa toques vindos do mouse do PC ou dos controles do Hub.
//          `access`: estado e atalho do serviço de Acessibilidade (executor de toques, Android).
// No iOS, `capture` abre o seletor de transmissão do ReplayKit; `touch` e `access` respondem
// "indisponível" (o iOS não deixa um app tocar a tela de outro).
const COMMANDS: &[&str] = &["watch", "start", "stop", "oled", "landscape", "lockscreen", "unlock", "immersive", "capture", "touch", "access"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").ios_path("ios").build();
}
