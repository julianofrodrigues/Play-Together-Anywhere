# Arquitetura

Versão documentada: v0.4.1, com os acréscimos até a v0.6.0 marcados em cada item.

## Visão geral

Aplicativo desktop com Tauri v2. O frontend (Vue 3) roda na webview do sistema. O backend (Rust) roda no processo principal e também hospeda um servidor HTTP/WebSocket na rede local, que atende a página de controle aberta no celular.

```
 Celular (navegador)                         PC
┌──────────────────────┐   HTTP + WebSocket  ┌───────────────────────────────────────────┐
│ controller/ (JS puro)│ ─────────────────►  │ server.rs (axum, 0.0.0.0:47800-47809)     │
│ botões, analógicos,  │  pacotes de 16 B    │        │                                  │
│ manete física        │ ◄─────────────────  │        ▼                                  │
└──────────────────────┘   JSON de controle  │ controllers.rs (Hub: pareamento + slots)  │
                                             │        │                  │               │
                                             │        ▼                  ▼               │
                                             │ gamepad.rs          evento Tauri          │
                                             │ ViGEmBus / mock     "controllers-changed" │
                                             │                           │               │
                                             └───────────────────────────┼───────────────┘
                                                                         ▼
                                             Frontend Vue (src/) ◄── invoke / listen
```

### Amigos (v0.3.0)

O amigo usa o app no PC dele. Os dois lados rodam o mesmo diálogo assinado (`auth.rs`) sobre um `Channel` (`transport.rs`), que esconde se o transporte é WebSocket ou WebRTC. Depois de aceito, o amigo entra no mesmo `Hub` dos celulares.

```
 PC do amigo (cliente)                              PC do host
┌────────────────────────┐   1. UDP broadcast     ┌─────────────────────────────────┐
│ friend.rs              │ ─────────────────────► │ discovery.rs (UDP 47810)        │
│  • descoberta (LAN)    │ ◄───────────────────── │  responde só a convite ativo    │
│  • WebRTC (Internet)   │   porta do servidor    │                                 │
│                        │                        │ server.rs  GET /peer (LAN)      │
│ useFriend.ts           │   2a. WebSocket (LAN)  │      │                          │
│  manete -> pacote      │ ═════════════════════► │      ▼                          │
│                        │   2b. WebRTC (Internet)│ peers.rs: diálogo assinado,     │
│                        │ ═════════════════════► │  cartão Aceitar/Recusar, trust  │
└────────────────────────┘   (STUN / TURN)        │      │ Credential::Approved     │
                                                  │      ▼                          │
                                                  │ controllers.rs (Hub) -> gamepad │
                                                  └─────────────────────────────────┘
```

### Transmissão de tela (v0.4)

Depois de conectados, qualquer PC pode transmitir uma janela (ou a tela inteira) e o som para até 8 pares. A sinalização usa a sessão já autenticada (a do `peers.rs` no dono da sala, a do `friend.rs` em quem entrou), então só pares aprovados recebem oferta. Vídeo, áudio e manetes vão por conexões WebRTC próprias da transmissão, uma por amigo.

```
 PC que transmite                                                 PCs que assistem (1 a 8)
┌───────────────────────────────────────────────┐               ┌──────────────────────────────┐
│ wgc_win.rs (janela) │ capture_win.rs (tela)    │               │ StreamPlayer.vue (WebView2)  │
│          └──── BGRA ────┘                      │               │  RTCPeerConnection           │
│ convert.rs: NV12 ─► encoder_win.rs: H.264 MFT  │  uma conexão  │  <video> (H.264 na GPU)      │
│ audio_win.rs: loopback ─► pacer ─► opus.rs     │  por amigo    │  getStats -> métricas        │
│          └──── media.rs (trilhas únicas) ──────┼─────────────► │                              │
│ sender.rs: ViewerConn por amigo                │               │  Gamepad API (até 4)         │
│   canal "input" ◄──────────────────────────────┼────────────── │  -> canal "input" (17 bytes) │
│   InputRouter ─► Hub ─► ViGEmBus               │               │                              │
│ mod.rs: StreamService (estado, sinalização) ◄──┼── streamOffer / streamAnswer / streamLeave / │
│   via sessão autenticada (peers.rs/friend.rs)  │   streamJoin / streamStop (JSON na sessão)   │
└───────────────────────────────────────────────┘               └──────────────────────────────┘
```

- **Uma codificação para todos.** `MediaPipeline` (`media.rs`) captura e codifica uma vez; as trilhas `TrackLocalStaticSample` entram em todas as `ViewerConn`, e o webrtc-rs copia cada pacote RTP para cada uma.
- **Threads.** `pta-capture` (abre a fonte e captura), `pta-encoder` (Media Foundation; codificadores de GPU são assíncronos e atendidos pelos eventos `METransformNeedInput`/`METransformHaveOutput`) e `pta-audio` (WASAPI + Opus). Entre a captura e o codificador há uma caixa de 1 quadro (`mailbox.rs`, v0.5.4): se o codificador atrasa, o quadro novo substitui o que esperava. A conversão para NV12 usa até 4 threads em imagens grandes (v0.5.4). As threads escrevem nas trilhas com `Handle::block_on` do runtime Tokio.
- **Congestionamento (v0.5.4).** Cada `ViewerConn` lê os relatórios RTCP do vídeo: PLI/FIR pedem quadro-chave (limitados a um a cada 500 ms pelo codificador) e a perda dos Receiver Reports alimenta um `LossController` (`congestion.rs`), que vira o `auto_cap` daquele amigo. A taxa efetiva é a menor entre a rota, os limites pedidos e os automáticos.
- **Fonte.** A janela é aberta pela interface `FrameSource`; a cópia GPU → CPU e a conversão para NV12 ficam em `Readback`. O id da janela vindo do frontend é conferido de novo contra a lista de janelas visíveis (`find_window`).
- **Qualidade.** `SendParams`: 20 Mbit/s e até 2560 px na LAN, 8 Mbit/s e até 1920 px na Internet, 60 FPS. Com algum amigo pela Internet, vale a da Internet para todos; a taxa muda em tempo real por `CODECAPI_AVEncCommonMeanBitRate`.
- **Manetes.** Cada amigo tem um `InputRouter`: a manete N dele ocupa um slot do `Hub` com `client_id` `stream-<chave>-<N>`. Se ele já é jogador da sala, a manete 1 usa o slot que ele já tem. Fechar a conexão libera os slots.
- **Player.** O `StreamPlayer` pede a oferta (`stream_viewer_offer`), responde com Opus estéreo e manda a resposta. Minimizado (Esc), ele fica escondido com a conexão aberta. O `DashboardView` guarda o estado `closed` / `open` / `minimized` e abre o player sozinho quando chega a resposta a "Voltar à transmissão" (`incoming.rejoin`).
- **Som (v0.6.0).** `audio_win.rs` captura o PC inteiro (loopback) ou só a árvore de processos de um app, incluindo ou excluindo (*process loopback*). A escolha vem de `stream_start` (`audio`), é validada e resolvida em `audio_target.rs` / `audio_plan` antes de a transmissão começar. Detalhes em [som.md](som.md).

### TV na mesma rede (v0.6.0)

O navegador da TV abre `http://<ip-do-PC>:47800/tv`. Depois de aprovada no PC (código de 4 dígitos), a TV vira um par da transmissão, como um amigo, mas só assiste. Detalhes em [tv.md](tv.md).

```
 TV (navegador)                                   PC (ou celular que transmite)
┌──────────────────────────┐  GET /tv, /tv.js     ┌──────────────────────────────────────────────┐
│ tv/index.html + tv.js    │ ───────────────────► │ server.rs (rotas /tv, /tv.js, /tv.css)       │
│  detecta WebRTC / MSE    │  WS /tv/ws (LAN)     │ tv.rs: hello -> código -> Aceitar no PC      │
│                          │ ◄══════════════════► │   (só rede local, mesma origem, token de     │
│  rota WebRTC: <video>    │  streamOffer/Answer  │    retomada) -> StreamService::register_tv   │
│   (DTLS-SRTP direto)     │ ◄─── WebRTC ──────── │ sender.rs: ViewerConn (InputRouter::disabled)│
│  rota MSE: MediaSource   │ ◄─── fMP4 no WS ──── │ mse.rs: Taps -> fmp4.rs (+ aac_win.rs)       │
└──────────────────────────┘                      └──────────────────────────────────────────────┘
```

## Estrutura de pastas

```
src/                           Frontend do PC (Vue 3, Composition API, TypeScript)
  main.ts                      Entrada; aplica o tema e monta o app
  App.vue                      Escolhe a tela conforme o estado da identidade
  types.ts                     Tipos que espelham as structs do Rust
  styles/tokens.css            Design tokens dos temas (também servido ao celular)
  styles/base.css              Painel, botão e estilos comuns
  assets/brand/                (v0.5.5) Logotipo do painel: logo-dark.png (Escuro) e logo-light.png (Claro)
  composables/
    useTheme.ts                Tema atual, troca e persistência
    useIdentity.ts             Carrega e cria a identidade
    useServerStatus.ts         Consulta o status do servidor a cada 5 s
    useControllers.ts          Slots em tempo real (evento) e ações mover/desconectar
    usePeers.ts                Host: convites, pedidos pendentes e amigos confiáveis (evento "peers-changed")
    useFriend.ts               Cliente: entrar na sala de um amigo (evento "friend-status") e enviar a manete
    friendPacket.ts            Manete do navegador (layout padrão) -> pacote de 16 bytes
    useStream.ts               Transmissão (evento "stream-changed"), ações e `streamViewerActive`
    streamMetrics.ts           Métricas do player (getStats), rota LAN/Internet, Opus estéreo, mensagem de 17 bytes
    padLayout.ts               (v0.5.4) XInput/D-Input: bit do pacote, rótulos e valor salvo
    usePadLayout.ts            (v0.5.4) Layout escolhido no app, salvo no aparelho e avisado à manete nativa
    relay.ts / useRelay.ts     (v0.5.4) Repasse dos celulares deste aparelho para a transmissão assistida
    usePadLink.ts              (v0.5.6) Modo controle direto: scan do QR Code do PC, conexão e sessão (evento "pad-link-status")
    padLinkQr.ts               (v0.5.6) Reconhece o QR Code do controle e adapta o status para a ControllerView
    audioChoice.ts             (v0.6.0) Escolha do som: regras dos nomes, lista de apps, preferências salvas, apps de conversa do Android
    useTv.ts                   (v0.6.0) TVs: endereço, pedidos e TVs conectadas (evento "tv-changed")
  views/
    OnboardingView.vue         Primeira execução: pede o Nick
    DashboardView.vue          Tela principal
  components/
    ThemeToggle.vue            Botão Escuro / Claro
    ServerStatusCard.vue       Cartão de status do servidor
    PairingDialog.vue          Botão "Conectar Controle Celular" e janela do QR Code
    PlayerSlots.vue            Painel de jogadores P1 a P4 (arrastar, mover, desconectar)
    InviteDialog.vue           Botão "Convidar amigo": link, QR Code e código de resposta
    JoinRequestCards.vue       Cartão "Aceitar / Recusar" com o Nick#ID de quem pediu entrada
    FriendRoom.vue             Cliente: colar o link, andamento da conexão, salas conhecidas
    TrustedPeers.vue           Lista de amigos confiáveis
    ConnectionBadge.vue        Indicador "LAN Direta" (verde) / "Internet P2P"
    StreamPanel.vue            Painel da transmissão: Transmitir, quem assiste, convidar, Assistir/Recusar, Voltar
    StreamSetupDialog.vue      Escolher a janela (ou tela inteira), os amigos e TVs e (v0.6.0) o som
    TvPanel.vue                (v0.6.0) Painel 📺 TV: endereço para a TV, Aceitar/Recusar com código, TVs conectadas
    StreamPlayer.vue           Player em tela cheia: métricas, minimizar, sair, reconectar, envio das manetes
    mobile/DirectController.vue (v0.5.6) Painel "Modo controle" do celular (boas-vindas e painel principal)
src-tauri/
  Cargo.toml                   Dependências Rust
  tauri.conf.json              Janela, CSP, ícones, build
  capabilities/default.json    Permissões da janela (core:default e core:window:allow-set-fullscreen)
  capabilities/mobile.json     Permissões extras só do celular (Deep Links, QR Code, pta-controller, vibração)
  icons/                       (v0.5.5) Ícones do app (PC, iOS) gerados de icons/source/app-icon.png com `tauri icon`
  windows/installer-hooks.nsh  (v0.5.6) Hook do instalador NSIS: recarrega o cache de ícones do Windows
  controller/                  Página do celular (index.html, controller.js, controller.css)
  tv/                          (v0.6.0) Página da TV (index.html, tv.js em ES5, tv.css), embutida no executável
    gamepad-map.js             Normalização de manetes físicas (perfis, calibração, sanitização)
tests/                         Testes da página do celular (Node + navegador headless)
  src/main.rs                  Entrada do executável
  src/lib.rs                   Monta o app, registra estado, comandos e o evento
  src/identity.rs              Identidade, acesso ao cofre e assinatura Ed25519
  src/auth.rs                  Diálogo assinado por Nick#ID (mensagens, assinaturas, provas de convite)
  src/invite.rs                Links `pta1:` (convite) e `pta1a:` (resposta WebRTC)
  src/peers.rs                 Host: convites, diálogo, cartão Aceitar/Recusar, descoberta
  src/friend.rs                Cliente: LAN primeiro, depois Internet; sessão e envio da entrada
  src/discovery.rs             UDP broadcast (porta 47810): responder e sondar
  src/rtc.rs                   WebRTC (STUN/TURN, oferta e resposta) e leitura de network.json
  src/transport.rs             `Channel`: WebSocket do axum, WebSocket cliente e canal de dados WebRTC
  src/trust.rs                 Amigos confiáveis e salas conhecidas (trust.json)
  src/protocol.rs              Pacote binário de 16 bytes
  src/gamepad.rs               Controle virtual Xbox 360 / DualShock 4: ViGEmBus (Windows) ou simulado
  src/controllers.rs           Hub: pareamento, slots, retomada, repasse de entrada
  src/server.rs                Servidor HTTP/WebSocket da rede local
  src/pad_link.rs              (v0.5.6) Modo controle direto do app: cliente do /ws do PC pelo QR Code, sem identidade
  src/tv.rs                    (v0.6.0) TVs: pedido com código, Aceitar/Recusar, retomada por token, sessão do /tv/ws
  src/stream/                  Transmissão de tela e som (v0.4)
    mod.rs                     StreamService: pares autorizados, transmissão com vários amigos, sair/voltar, comandos
    media.rs                   MediaPipeline: captura + codificação uma vez, trilhas compartilhadas, SendParams
    sender.rs                  ViewerConn (WebRTC de um amigo) e InputRouter (manetes dele -> Hub, 0 a 7)
    congestion.rs              (v0.5.4) LossController (taxa pela perda RTCP) e KeyframeGate
    mailbox.rs                 (v0.5.4) Caixa de 1 quadro entre a captura e o codificador (sempre o mais novo)
    capture_win.rs             FrameSource, Readback (GPU -> CPU) e tela inteira (DXGI Desktop Duplication)
    wgc_win.rs                 Janela (Windows Graphics Capture) e lista de janelas
    convert.rs                 BGRA -> NV12 (BT.709, redução 2x)
    encoder_win.rs             H.264 pelo Media Foundation (GPU primeiro, software depois)
    audio_win.rs               Som por WASAPI: loopback do PC inteiro ou (v0.6.0) process loopback de um app; lista de processos
    audio_target.rs            (v0.6.0) Escolha do som (AudioChoice), validação dos nomes e processo mais alto de um app
    fmp4.rs                    (v0.6.0) Empacotador fMP4 (init + moof/mdat) e leitura do SPS, para a rota MSE da TV
    mse.rs                     (v0.6.0) Rota MSE da TV: quadros já codificados + AAC pelo WebSocket, com limite de fila
    aac_win.rs                 (v0.6.0) Codificador AAC-LC do Media Foundation (só para TVs na rota MSE)
    pacer.rs                   Quadros de áudio de 10 ms alinhados ao relógio
    opus.rs                    Codificador Opus (unsafe-libopus)
    tests.rs                   Sinalização, sair/voltar e o teste de ponta a ponta com dois receptores
    tests_tv.rs                (v0.6.0) Escolha do som contra a fonte e as regras da TV (só assiste)
```

## Estado gerenciado pelo Tauri

Registrado em `lib.rs`:

| Estado | Tipo | Função |
| --- | --- | --- |
| Identidade | `Arc<IdentityService>` | Lê, cria e assina com a identidade do cofre. Compartilhada com `peers` e `friend` |
| Servidor | `LocalServer` | Porta, status e início do pareamento (criado no `setup`, depois do `PeerService`) |
| Hub | `Arc<Hub>` | Slots e pareamento, compartilhado com o servidor |
| Convites | `Arc<PeerService>` | Convites, pedidos pendentes, descoberta e sessão do host (v0.3.0) |
| Cliente | `Arc<FriendClient>` | Entrada na sala de um amigo (v0.3.0) |
| Transmissão | `Arc<StreamService>` | Transmissões enviada e recebida (v0.4). Ligado ao `PeerService` e ao `FriendClient` por `set_stream`: cada sessão autenticada se registra com um `LinkGuard` |
| TVs | `Arc<TvService>` | (v0.6.0) Pedidos, TVs aprovadas e retomadas. Ligado ao `StreamService` (cada TV aprovada se registra com `register_tv`) e ao `LocalServer` (`start_with_tv`) |

Os arquivos `trust.json` e `network.json` ficam em `app_data_dir()` (no Windows, `%APPDATA%\org.playtogetheranywhere.app`). O `TrustStore` é compartilhado entre o host e o cliente.

O `Hub` recebe o backend de controle virtual (`gamepad::default_backend()`): ViGEmBus no Windows, simulado nos demais sistemas. Um listener registrado no `setup` emite o evento `controllers-changed` com o estado completo sempre que algo muda.

## Fluxo de inicialização

1. `index.html` lê o tema salvo e define `data-theme` antes da primeira pintura.
2. `main.ts` chama `initTheme()` e monta o Vue.
3. `App.vue` chama `get_identity`:
   - Existe identidade: mostra `DashboardView`.
   - Não existe: mostra `OnboardingView`. O envio chama `create_identity` e depois mostra o `DashboardView`.
   - Erro de leitura do cofre: mostra mensagem com botão "Tentar novamente".
4. No `DashboardView`:
   - `ServerStatusCard` consulta `server_status` ao montar e a cada 5 segundos.
   - `useControllers` registra o listener de `controllers-changed` e busca `controllers_snapshot`.

## Comandos e eventos Tauri

| Comando | Argumentos | Retorno |
| --- | --- | --- |
| `get_identity` | nenhum | `PublicIdentity` ou `null` |
| `create_identity` | `nick: string` | `PublicIdentity`, ou erro em texto |
| `server_status` | nenhum | `ServerStatus` |
| `pairing_start` | `host?: string` | `PairingInfo` (URL, QR em SVG, código, validade, redes) |
| `pairing_stop` | nenhum | nada |
| `controllers_snapshot` | nenhum | `ControllersSnapshot` |
| `controller_disconnect` | `id: string` | `boolean` (achou e desconectou) |
| `controller_move` | `id: string`, `slot: 1..4` | nada, ou erro em texto |
| `invite_create` | nenhum | `InviteInfo` (link, QR em SVG ou `null`, validade, se tem Internet, se tem TURN) |
| `invite_cancel` | `hint: string` | `boolean` |
| `invite_submit_answer` | `code: string` (`pta1a:…`) | nada, ou erro em texto |
| `peers_snapshot` | nenhum | `PeersSnapshot` (pendentes, convites, confiáveis) |
| `peer_decide` | `id: number`, `accept: boolean`, `trust: boolean` | nada, ou erro em texto |
| `peer_untrust` | `publicKey: string` | `boolean` |
| `friend_join` | `link: string` (`pta1:…`) | nada, ou erro em texto. O andamento chega pelo evento |
| `friend_reconnect` | `publicKey: string` (do host) | nada, ou erro em texto |
| `friend_leave` | nenhum | nada |
| `friend_input` | `packet: number[16]` | nada, ou erro se o pacote for inválido |
| `friend_status` | nenhum | `FriendStatus` |
| `friend_hosts` | nenhum | `KnownHost[]` |
| `friend_forget_host` | `publicKey: string` | `boolean` |
| `stream_snapshot` | nenhum | `StreamSnapshot` (pares, transmissão enviada, transmissão recebida, aviso) |
| `stream_sources` | nenhum | `SourceList` (`canCaptureWindows`, `windows`) |
| `stream_start` | `source: { kind: "monitor" }` ou `{ kind: "window", id }`, `linkIds: number[]`, (v0.6.0) `audio?: AudioChoice` (`{kind:"window"}`, `{kind:"system"}`, `{kind:"app",exe}`, `{kind:"exclude",apps}`) | nada, ou erro em texto |
| `stream_audio_apps` | nenhum | (v0.6.0) `string[]`: executáveis dos apps com janela aberta |
| `tv_info` | nenhum | (v0.6.0) `TvInfo` (`urls` para digitar na TV, `snapshot`) |
| `tv_decide` | `id: number`, `accept: boolean` | (v0.6.0) nada, ou erro (pedido expirou, TVs demais) |
| `tv_disconnect` | `id: number` | (v0.6.0) `boolean`. Também apaga a retomada da TV |
| `stream_invite` | `linkId: number` | nada, ou erro em texto |
| `stream_stop` | nenhum | nada |
| `stream_viewer_offer` | `sid: number` | `ViewerOffer` (SDP, par, rota, servidores ICE) |
| `stream_viewer_answer` | `sid: number`, `sdp: string` | nada, ou erro em texto |
| `stream_viewer_leave` | `sid: number`, `reason?: string` | nada |
| `stream_viewer_rejoin` | `sid: number` | nada, ou erro em texto |
| `stream_viewer_dismiss` | `sid: number` | nada |
| `stream_clear_notice` | nenhum | nada |
| `native_pad_forward` | `on: boolean` | nada. (v0.5.3) Liga a entrega da manete nativa do celular à interface durante o Remote Play. No Desktop não tem efeito |
| `native_pad_layout` | `dinput: boolean` | nada. (v0.5.4) A manete nativa do celular passa a levar o bit D-Input (PlayStation), como o toque |
| `controllers_relay` | `on: boolean` | nada. (v0.5.4) Enquanto o player está aberto, repassa os celulares pareados aqui (QR/código) para a transmissão assistida. Veja [protocolo.md](protocolo.md#v054-repasse-dos-celulares-de-quem-assiste) |

Evento `stream-changed`: payload `StreamSnapshot`, emitido a cada mudança (par conectou, amigo começou a assistir, transmissão acabou). Desde a v0.5.3, cada `ViewerView` traz `maxBitrate` (limite pedido pelo Remote Play do celular, ou `null`).

Evento `native-pad-input` (v0.5.3, só no celular e só com `native_pad_forward(true)`): payload `{ connected: boolean, packet: number[16] }`. Veja [remote-play.md](remote-play.md).

Evento `relay-input` (v0.5.4, só com `controllers_relay(true)`): payload `{ slot: 1..4, packet: number[16] }`, o pacote já validado de um celular pareado neste aparelho. O player o envia pelo canal `input` como manete `3 + slot`. Desde a v0.5.4, cada `ViewerView` traz também `autoBitrate` (limite automático pela perda da rede dele) e `maxWidth` (largura pedida pela tela dele), e cada `DeviceView` traz `relayed`. `InviteInfo` traz `qrScope` (`full` ou `lan`).

(v0.6.0) Evento `tv-changed`: payload `TvSnapshot` (`pending` com `id`, `name`, `code`, `address`, `route`; `tvs` com `id`, `name`, `address`, `route`, `linkId`). Cada `LinkView` traz `tv` (`"webrtc"`, `"mse"` ou `null`), e `OutgoingView` traz `audio` e `audioNote`.

Evento `peers-changed`: payload `PeersSnapshot`. Evento `friend-status`: payload `FriendStatus` (`phase`, `route`, `host`, `slot`, `message`, `answerCode`).

Evento `controllers-changed`: payload é um `ControllersSnapshot` completo (`slots`, `pairing`, `backend`). É emitido após cada mudança, com o estado do `Hub` já liberado. Um pacote de entrada só dispara o evento quando a origem muda entre toque e manete, ou quando o modo muda entre XInput e D-Input.

Os tipos TypeScript estão em `src/types.ts` e espelham as structs Rust (campos em camelCase). Ao mudar uma struct, atualize o tipo correspondente.

## Servidor local

- Escuta em `0.0.0.0` na primeira porta livre de 47800 a 47809. Se todas estiverem ocupadas, usa uma porta escolhida pelo sistema.
- Roda numa thread própria (`lan-server`) com runtime Tokio de thread única.
- Rotas: `GET /` (página), `/controller.js`, `/gamepad-map.js`, `/controller.css`, `/tokens.css`, `/health`, `GET /ws` (WebSocket dos celulares), `GET /peer` (WebSocket do app de um amigo, v0.3.0) e (v0.6.0) `GET /tv`, `/tv.js`, `/tv.css` e `GET /tv/ws` (página e WebSocket da TV). Qualquer outro caminho dá 404.
- O servidor usa `ConnectInfo` para saber de onde veio a conexão em `/peer`: endereço local ou privado vale como "LAN Direta"; endereço público (porta aberta no roteador) vale como "Internet".
- A página do controle é embutida no executável com `include_str!`. Mudar `controller/` exige recompilar.
- `/tokens.css` é o próprio `src/styles/tokens.css` do frontend do PC (`include_str!("../../src/styles/tokens.css")`). Mudar as cores do PC muda as do celular na próxima compilação.
- `server_status` abre uma conexão real com `127.0.0.1:<porta>` para confirmar que o servidor está de pé. O endereço mostrado usa o primeiro IP privado da máquina.
- Se nenhuma porta puder ser aberta, o status mostra "Offline" com a mensagem de erro.

Detalhes do protocolo em [protocolo.md](protocolo.md). Regras de pareamento e slots em [controles.md](controles.md).

## Segurança

- A chave privada da identidade fica só no Rust e no cofre do SO. Nenhum comando a devolve.
- CSP da janela do app restrita a `'self'` e ao canal IPC do Tauri.
- Permissões da janela limitadas a `core:default` e `core:window:allow-set-fullscreen` (player da transmissão).
- A transmissão só é oferecida a pares de sessões autenticadas, só depois de quem assiste clicar em **Jogar** (até a v0.5.3, **Assistir**), e só a janela escolhida é capturada.
- (v0.5.4) O repasse para a transmissão só leva celulares pareados no próprio aparelho (QR/código), só enquanto o player está aberto, e cada pacote é validado antes de sair. Amigos e manetes vindas de outra transmissão nunca são repassados.
- (v0.5.4) A oferta comprimida do QR Code do convite é descomprimida com limite de 16 KB (proteção contra "bomba de compressão"). Vídeo, áudio e manetes vão criptografados pelo WebRTC (DTLS-SRTP).
- O servidor na rede local exige credencial (token do QR, código de 6 dígitos ou chave de retomada) para abrir o WebSocket. A página em si é pública.
- O tráfego na rede local não é criptografado (HTTP e WebSocket simples). Recomendado só em redes de confiança.
- (v0.6.0) TV: o `/tv/ws` só aceita a rede local e a mesma origem; a TV só vira destino depois de **Aceitar** no PC, com o código conferido nos dois lados; ela só assiste (sem ofertas, sem parar a transmissão, sem manetes, sem mouse); a retomada usa um token de 256 bits do qual o PC guarda só o hash. Na rota MSE a mídia vai sem criptografia na rede local. Tabela completa em [tv.md](tv.md#segurança).
- (v0.6.0) Som: os nomes de apps vindos da interface são validados no Rust (só o nome do executável, sem caminho); um app que não abre o *process loopback* deixa a transmissão sem som, nunca com o som do PC inteiro. Veja [som.md](som.md).
- Mais detalhes em [controles.md](controles.md#segurança).

## Configuração da janela

`dragDropEnabled` está `false` em `tauri.conf.json`. Com o valor padrão, o Tauri intercepta arrastar e soltar no Windows e o arrastar de cartões entre slots (HTML5 drag and drop) não funciona.

## Testes

- `cargo test`: backend (inline em cada módulo Rust). O teste de ponta a ponta da transmissão roda só com `--ignored`.
- `npm run test:friend` e `npm run test:stream`: pacote do amigo e métricas do player, no Node.
- `npm run test:controller`: página do celular.
  - `tests/gamepad-map.test.mjs`: testes de unidade da normalização de manetes, no Node.
  - `tests/controller-ui.test.mjs`: a página num navegador headless.
  - `tests/support/browser.mjs`: abre o navegador e fala com ele por CDP.

Veja [testes.md](testes.md).
