# Controle adaptativo e tela bloqueada (v0.5.2)

> **Mudanças da v0.5.4:**
> - A tela de controle **não abre mais sozinha** ao entrar na sala. O painel da sala (lobby) oferece **📺 Jogar com a tela** e **🎮 Usar só como controle**. A sessão de controle (leitura nativa da manete, Foreground Service) continua começando na conexão, como antes.
> - Botão **🎮 XInput (Xbox) / 🎮 D-Input (PS)** na barra da tela de controle (`usePadLayout.ts`). O bit `FLAG_DINPUT` vai em todo pacote do toque e da Gamepad API (`withLayout`) e, pelo comando `native_pad_layout`, nos pacotes da manete nativa (`native_pad::to_packet`). O controle virtual mostra L1/L2/R1/R2, △ ○ ✕ □ e as cores PlayStation.
> - `TouchController.vue`: botões ~15% menores; Select, Home e Start no topo.

Etapa 5.2. Vale só para o app do celular (Android e iOS). O Desktop não muda: todas as peças novas
ficam atrás de `isMobile` no frontend e de `cfg(mobile)` / dependências só do celular no Rust. A
única mudança compartilhada é a regra de prioridade em `friend.rs`, que o Desktop nunca liga.

## Visão geral

```
Manete Bluetooth / USB-C (OTG)
        │  KeyEvent / MotionEvent (Android)   ·   GCController (iOS)
        ▼
plugin pta-controller (Kotlin / Swift) ── JNI / FFI ──► Rust: native_pad.rs ──► FriendClient::send_native_input
        │                                                                           │ (prioridade sobre a interface)
        │ watch (Channel): nome, bateria, conexão                                    ▼
        ▼                                                                   sala do amigo (LAN WebSocket
Vue: useNativePad.ts ─► ControllerView.vue                                  ou WebRTC DataChannel)
                         ├─ sem manete: TouchController.vue ─► friend_input ─┘
                         ├─ com manete: PhysicalPadStatus.vue
                         └─ 🔒: OledLock.vue (Modo Tela Bloqueada / Economia OLED)
```

| Peça | Arquivo |
| --- | --- |
| Plugin nativo (Rust, JNI/FFI) | `src-tauri/plugins/pta-controller/src/lib.rs` |
| Leitura da manete no Android | `src-tauri/plugins/pta-controller/android/src/main/java/PadInput.kt` |
| Detecção, comandos e Modo OLED no Android | `.../ControllerPlugin.kt` |
| Foreground Service + WakeLock | `.../PadSessionService.kt` |
| iOS (GameController, Modo OLED) | `src-tauri/plugins/pta-controller/ios/Sources/ControllerPlugin.swift` |
| Estado cru → pacote de 16 bytes | `src-tauri/src/native_pad.rs` |
| Prioridade da manete física | `src-tauri/src/friend.rs` (`send_native_input`, `send_ui_input`) |
| Tela de controle | `src/views/ControllerView.vue` |
| Controle virtual de toque | `src/components/mobile/TouchController.vue` + `src/composables/touchPad.ts` |
| Cartão da manete | `src/components/mobile/PhysicalPadStatus.vue` |
| Modo Tela Bloqueada / OLED | `src/components/mobile/OledLock.vue` |
| Sessão ligada à conexão | `src/composables/useControllerSession.ts` |
| Resposta tátil | `src/composables/useHaptics.ts` (plugin oficial `haptics`) |

## 1. Detecção da manete física

- **Android:** `InputManager.InputDeviceListener` avisa conexão, desconexão e mudança. Conta como
  manete todo `InputDevice` não virtual com fonte `SOURCE_GAMEPAD` ou `SOURCE_JOYSTICK`. A conexão
  é "USB" se o par vendor/product aparece em `UsbManager.deviceList`; senão, "Bluetooth". A bateria
  vem de `InputDevice.getBatteryState()` (Android 12+) e é atualizada a cada 30 s.
- **iOS:** notificações `GCControllerDidConnect` / `GCControllerDidDisconnect`, nome em
  `vendorName`, bateria em `GCController.battery` (iOS 14+).
- **Fallback:** sem o plugin (ou com a ponte JNI quebrada, `bridge: false`), a tela de controle lê a
  Gamepad API da WebView, como no Desktop.

A primeira manete conectada é a principal. Se ela desconectar, a próxima assume.

## 2. Interface adaptativa

- **Sem manete:** controle virtual Xbox completo (LT/LB/RB/RT, dois analógicos com L3/R3, D-Pad com
  diagonais, A/B/X/Y, Select/Home/Start). Multitoque por Pointer Events, arrastar o dedo troca de
  botão, e cada botão novo dá uma resposta tátil (`impactFeedback("light")`; pode ser desligada no
  botão 📳 Vibração).
- **Manete conectada:** o controle virtual some com uma transição de 220 ms e aparece o cartão com
  nome, conexão, bateria e o slot (P1-P4). A entrada passa a ser 100% da manete.
- **Manete desconectada:** os botões da tela voltam **na hora** (sem transição de entrada). A sessão
  com o PC é a mesma, então o slot não muda; só o indicador do PC passa de "🎮 Manete física" para
  "👆 Toque".
- Cores, bordas e fundo vêm dos tokens dos temas (Modo Escuro e Modo Claro), com as mesmas cores de
  identidade de A/B/X/Y da página do controle.

### Prioridade de 100% para a manete física

O código nativo manda o estado direto ao Rust. `FriendClient::send_native_input(connected, …)` liga
a prioridade enquanto a manete estiver conectada; nesse tempo, `friend_input` (toque ou Gamepad API)
é ignorado. Ao desconectar, o nativo manda um pacote neutro com `connected = false`: tudo é solto no
PC do amigo e o toque volta a valer. Teste: `same_network_connects_directly_over_lan` em `friend.rs`.

## 3. Tela bloqueada

### Android: Foreground Service

Enquanto o celular estiver numa sala (não só com a tela de controle aberta), `start` liga:

- `PadSessionService`, um Foreground Service do tipo `connectedDevice` com a notificação persistente
  **"Controle Ativo - Play Together Anywhere"** (texto: "P2 na sala de Ana#4821");
- WakeLock **parcial** (CPU acordada, renovado a cada atualização, limite de 6 h) e WifiLock;
- tela sempre ligada (`FLAG_KEEP_SCREEN_ON`).

**Por cima da tela de bloqueio, só o controle.** Quem liga `setShowWhenLocked` é a tela de controle
(comando `lockscreen`, ao abrir; desligado ao fechar). Para sair dela (**✕ Fechar** ou **Sair da
sala**) o app chama `unlock`, que pede o desbloqueio do sistema (`requestDismissKeyguard`: PIN,
digital, padrão). Assim, quem pegar o celular bloqueado não chega à identidade, aos convites nem
às aprovações. A notificação usa `VISIBILITY_PRIVATE`: na tela de bloqueio aparece só o título,
sem o Nick#ID do dono da sala.

A conexão com o PC (WebSocket na LAN ou WebRTC DataChannel pela Internet) e o heartbeat de 1 s ficam
no Rust e continuam com a tela bloqueada. Ao bloquear, a leitura nativa manda "soltar tudo", para
nenhum botão ficar preso no PC do amigo. `stop` (sair da sala) desliga tudo; fechar o app pela lista
de recentes também encerra o serviço.

**Limite do Android:** com o painel apagado, o sistema não entrega eventos de manete a nenhum app
(só o "acordar"). A sessão, o slot e a conexão continuam; os comandos voltam assim que a tela acende,
já por cima da tela de bloqueio. Para jogar com a tela "desligada", use o Modo Tela Bloqueada abaixo,
que mantém o painel ligado em preto.

### Modo Tela Bloqueada / Economia OLED (Android e iOS)

Botão **🔒 Tela bloqueada** na tela de controle:

- tela preta pura (`#000`; num painel OLED os pixels ficam apagados), brilho mínimo (1% no Android,
  0 no iOS) e barras do sistema escondidas;
- a tela não apaga sozinha (`FLAG_KEEP_SCREEN_ON` / `isIdleTimerDisabled`), então o Bluetooth, a
  manete e a conexão seguem ativos;
- todos os toques são bloqueados; para sair, **toque e segure por 3 segundos**;
- o texto discreto muda de lugar a cada minuto para não marcar a tela.

No iOS este é o modo para "tela bloqueada": o sistema suspende apps em segundo plano e não há modo
de segundo plano para manetes.

## Permissões

| Onde | Permissão | Por quê |
| --- | --- | --- |
| Android (manifest do plugin) | `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_CONNECTED_DEVICE` | Serviço em primeiro plano |
| | `WAKE_LOCK`, `ACCESS_WIFI_STATE`, `CHANGE_WIFI_MULTICAST_STATE` | CPU e Wi-Fi ativos com a tela apagada |
| | `POST_NOTIFICATIONS` (Android 13+, pedida ao entrar na sala) | Mostrar "Controle Ativo". Negada, o serviço funciona igual, sem a notificação na gaveta |
| | `VIBRATE` (plugin `haptics`) | Resposta tátil |
| Tauri (`capabilities/mobile.json`) | `pta-controller:default`, `haptics:allow-impact-feedback` | Comandos do frontend |

## Testes

- `cargo test` (Desktop): `native_pad.rs` (zona morta radial, Y invertido, gatilhos, valores
  inválidos, pacote neutro sem manete) e a prioridade nativa em `friend.rs`.
- `node --test tests/touch-pad.test.mjs`: D-Pad (8 setores), analógico, resposta tátil, pacote do toque.
- No aparelho: roteiro do README (seção v0.5.2).

**Não verificado nesta etapa:** compilação e execução no iOS (precisa de macOS com Xcode). O código
Swift segue a API do Tauri e do GameController, mas ainda não foi compilado.
