# Celular Host (v0.5.5): transmitir a tela, mouse do PC e Hub de controles

O celular passa a fazer tudo o que o Desktop faz (receber e transmitir streams, amigos `Nick#ID`, aprovar convites, slots P1 a P4, Modo Escuro e Modo Claro) e mais três coisas que só ele tem. Nenhuma tela foi duplicada: o Rust do Desktop é o mesmo, e só a captura e a execução de toques são nativas.

## Visão geral

```text
Android  MediaProjection -> VirtualDisplay -> MediaCodec H.264 (hardware) --JNI--+
         AudioPlaybackCapture -> AudioRecord (PCM 48 kHz) -------------JNI--------+--> stream/ingest.rs
iOS      ReplayKit extension -> VideoToolbox H.264 + PCM --soquete 127.0.0.1------+        |
                                                                                           v
                              MediaPipeline (trilhas WebRTC) -> uma conexão por amigo -> PC / TV (player)
                                                                                           |
PC: mouse ---- {"type":"pointer",...} (canal "input") ----> stream/touch.rs -> TouchInjectorService (Android)
Outros celulares (Hub) -- pacotes de controle --> controllers.rs --tap--> pad_touch.rs -> TouchInjectorService
```

| Peça | Arquivo | Função |
| --- | --- | --- |
| Entrada de mídia codificada | `src-tauri/src/stream/ingest.rs` | Recebe H.264 (Annex B) e PCM do nativo, codifica o som em Opus e escreve nas trilhas WebRTC. Contrato e formato do soquete local documentados no topo do arquivo |
| Fonte `Device` | `stream/media.rs` (`CaptureSource::Device`) | Faz `MediaPipeline::start` usar o `ingest` em vez da captura do Windows |
| Mouse como dedo (validação) | `stream/touch.rs` | Valida eventos de ponteiro, limita taxa, um amigo por vez, solta dedos esquecidos |
| Permissão, perfil, comandos | `stream/mod.rs` | `stream_touch_control`, `stream_profile`, mensagem `caps` ao player |
| Mapeamento do mouse | `src/composables/pointerMap.ts` | Posição do mouse sobre a imagem (sem as faixas pretas) e mensagens |
| Controles do Hub viram toques | `src-tauri/src/pad_touch.rs` | Botões e analógicos dos outros jogadores em toques; opções do modo Hub |
| Hub: P1 reservado e `tap` | `src-tauri/src/controllers.rs` | `set_host_slot_reserved`, `set_input_tap` |
| Captura Android | `plugins/pta-controller/android/.../ScreenCaptureService.kt`, `ScreenBridge.kt` | Foreground Service `mediaProjection`, `MediaCodec`, áudio interno |
| Executor de toques Android | `.../TouchInjectorService.kt` | Serviço de Acessibilidade que só executa gestos |
| Captura iOS | `src-tauri/ios-broadcast-extension/` | Broadcast Upload Extension (ReplayKit) |
| Interface | `StreamSetupDialog.vue`, `StreamPanel.vue`, `StreamPlayer.vue`, `mobile/HubPanel.vue` | Escolha da fonte, painel da sala, mouse no player, Hub |

## 1. Capturar a tela e o som

**Android** (`ScreenCaptureService`): o frontend chama o comando `capture`, o sistema mostra o consentimento e o serviço sobe em primeiro plano (tipo `mediaProjection`; no Android 14 a ordem é: serviço em primeiro plano, `getMediaProjection`, `registerCallback`, `createVirtualDisplay`). O codificador é H.264 Baseline, CBR, sem B-frames, `KEY_LATENCY=0`, prioridade tempo real, quadro-chave a cada 4 s (igual ao Desktop) e a repetição do último quadro com a tela parada. O SPS/PPS é guardado e posto na frente de todo quadro-chave. Os pedidos do Rust (taxa, quadro-chave, fim) chegam por `ScreenBridge.control()` a cada 250 ms. Ao girar o aparelho o `VirtualDisplay` é redimensionado (o Android 14 só deixa criar um) e um codificador novo assume a superfície.

**iOS**: a extensão (outro processo, ~50 MB) só captura e codifica e fala com o app pelo soquete local. Passo a passo para adicioná-la ao Xcode: [src-tauri/ios-broadcast-extension/README.md](../src-tauri/ios-broadcast-extension/README.md).

**No Rust**, `CaptureSource::Device` (`{"kind":"device"}`) só vale em Android e iOS (`CAN_SEND_DEVICE`). Quadros P antes do primeiro quadro-chave são descartados e pedem um quadro-chave; fila cheia (rede lenta) descarta e pede um novo.

**(v0.6.0) Apps de conversa fora do som (Android 10+):** com **Tirar do som os apps de conversa** marcado (etapa **3. Som**), o comando `capture` recebe `excludePackages` (Discord, WhatsApp, Telegram, Skype, Zoom, Teams). O `ScreenCaptureService` acha o UID de cada um instalado e chama `excludeUid` na `AudioPlaybackCaptureConfiguration`. Só valem os pacotes do `<queries>` do manifesto do plugin (o Android 11+ esconde os outros, e o app não pede `QUERY_ALL_PACKAGES`); `safePackages` aceita só nomes de pacote válidos, no máximo 16. As chamadas de voz já ficavam de fora (`USAGE_VOICE_COMMUNICATION` não é capturável). O resultado da captura traz `excluded` (quantos apps tiveram o som tirado). Veja [som.md](som.md#no-celular-android).

**(v0.6.0) TV:** o celular também transmite para a TV pela página `/tv` (o servidor local roda no celular também). Pela rota MSE a TV recebe só a imagem, porque o codificador AAC é do Windows. Veja [tv.md](tv.md).

## 2. Mouse do PC na tela do celular

Fluxo: o dono liga **Permitir que o mouse do PC toque a tela** (`stream_touch_control`), o celular avisa os players por `{"type":"caps","touch":true}` (reenviado a cada 1 s desde a v0.5.6, porque o canal não retransmite), e o player mostra **🖱️ Mouse na tela**.

Mensagens do player (texto no canal "input", até 256 bytes), coordenadas **normalizadas** 0 a 1 sobre a imagem transmitida:

```json
{"type":"pointer","action":"down","x":0.5,"y":0.25}
{"type":"pointer","action":"move","x":0.55,"y":0.25}
{"type":"pointer","action":"up","x":0.55,"y":0.25}
{"type":"pointer","action":"scroll","x":0.5,"y":0.5,"dx":0,"dy":-0.2}
```

`id` (0 a 8, padrão 0) e `pressure` (0 a 1, padrão 1) são opcionais. **Mapeamento:** `object-fit: contain` deixa faixas pretas quando a proporção da janela difere da do celular. `containRect`/`normalize` (`pointerMap.ts`) descontam as faixas: o centro da imagem é sempre (0,5; 0,5), e um clique numa faixa preta não toca nada (arrastar para fora segura o dedo na borda). Como o codificador estica a imagem por igual, as coordenadas continuam exatas mesmo com tamanho arredondado para múltiplo de 16.

**Segurança** (`touch.rs`, `stream/mod.rs`): desligado em toda transmissão nova; só a fonte `Device`; só amigos que assistem (`Watching`) e na geração atual da conexão; um amigo por vez; NaN/valores fora da faixa são descartados ou limitados; `move` limitado a ~120 por segundo; `up` e `cancel` vão 3 vezes pelo player; dedo sem notícia por 1,5 s é solto; desligar a permissão, sair, cair ou encerrar solta tudo. No Android o serviço de Acessibilidade declara só `canPerformGestures` (sem eventos, sem ler a tela).

**Se o mouse chega mas a tela não reage** (painel **Transmissão de tela**, com a permissão do mouse ligada, mostra duas linhas de diagnóstico):

| O que aparece | Significado |
| --- | --- |
| `0 toques recebidos do PC` | O PC não está mandando. Confira se o botão **Mouse na tela** está ligado no player. |
| `recebidos` sobe, `erro: ... Acessibilidade ... desligado` | O serviço **Play Together Anywhere (toques)** não está ligado em Configurações > Acessibilidade. |
| Serviço ligado e `gestos enviados` fica em 0 | O toque chegou ao Android mas não virou gesto. Veja `adb logcat -s PtaTouch`. |
| `cancelados` sobe | O Android cancelou o gesto (outro gesto em andamento, ou a tela do sistema bloqueou o toque). |
| `recusados` sobe | O sistema não aceitou o gesto: o serviço foi ligado sem a permissão de gestos. Desligue e ligue o serviço de novo. |

No Android 13 ou mais novo, um app instalado fora da Play Store (APK) tem a opção **Acessibilidade** bloqueada ("Configuração restrita"). Libere em Configurações > Apps > Play Together Anywhere > menu de três pontos > **Permitir configurações restritas**, e só então ligue o serviço.

**Como o toque é executado** (`TouchInjectorService`): o Android só aceita gestos prontos. Cada lote de eventos vira um gesto curto com todos os dedos ainda na tela (`willContinue` + `continueStroke`, API 26+), e o próximo só sai quando o anterior termina. No Android 7 (API 24 e 25) não há continuação: o dedo vira um toque novo a cada gesto (arrastar fica entrecortado).

### (v0.5.6) Atraso alto e quedas na rede local: diagnóstico e correção

| Sintoma | Causa | Correção |
| --- | --- | --- |
| Atraso alto e "rajadas" de toque, conexão que cai sozinha com o jogo na frente | A captura (`ScreenCaptureService`) não segurava trava de Wi-Fi. Com o app em segundo plano, o Android põe o rádio em economia de energia (acorda só a cada beacon do roteador): pacotes chegam em grupos, com centenas de ms de atraso, e a conexão pode ficar sem resposta tempo bastante para o player reconectar. O modo controle (`PadSessionService`) já segurava a trava | Enquanto transmite, a captura segura `WIFI_MODE_FULL_HIGH_PERF` e, no Android 10+, `WIFI_MODE_FULL_LOW_LATENCY`. Soltas ao parar |
| O arrastar fica atrás do mouse (cada vez mais) | A duração de cada trecho do gesto era "tempo desde o último envio". Como o próximo só sai quando o anterior termina, esse tempo inclui a duração do trecho anterior: os trechos cresciam até o limite de 80 ms | 16 ms com o dedo andando e 48 ms com o dedo parado (segurando). A lógica de clique, toque longo e arrastar não mudou |
| O botão **🖱️ Mouse na tela** desliga sozinho | O aviso `caps` ia a cada 2 s num canal sem retransmissão; 3 perdidos seguidos (Wi-Fi em economia) passavam do limite de 6,5 s | `caps` a cada 1 s: precisam se perder 6 seguidos |

Também saiu o log por lote de toques no `ControllerPlugin.touch` (dezenas por segundo no logcat com o mouse andando).

## 3. Hub Multi-Controles

O celular Host já aceitava convites `Nick#ID`, QR Code e código (mesmo `server.rs`/`peers.rs`/`friend.rs` do Desktop) e o painel de sala (aprovar/recusar, slots, desconectar). Novidades:

- **P1 reservado** (`Hub::set_host_slot_reserved`): quem entra começa no P2.
- **Botões viram toques** (`pad_touch.rs`): botão apertado = dedo no ponto do layout; analógico = dedo que se afasta do centro (Y invertido, zona morta radial de 20% com reescala; o D-pad vale como analógico esquerdo enquanto o analógico está parado); LT e RT são botões acima de 50%. Ids de dedo 100 a 139 (separados dos 0 a 9 do mouse). Saiu/trocou de slot/desconectou: o `tap` recebe estado neutro e os dedos sobem.
- **Layout próprio:** `pad-touch.json` na pasta de dados do app (`PadTouchMap`: `leftStick`, `rightStick`, até 8 `buttons`; validado, e em caso de erro vale o padrão).
- **Encaminhar a sessão ao PC:** quando o Host joga no PC (Remote Play), os celulares pareados por QR Code ou código seguem para o PC como manetes 4 a 7 (`Hub::set_relay`, v0.5.4).
- **Bloqueio de plataforma:** iOS não tem como tocar a tela, então o mapeamento fica indisponível; o resto do Hub funciona.
- Slots: 4 (P1 a P4). Pareamento por Bluetooth não existe (a página do controle é uma WebView, sem Bluetooth).

## 4. Painel de sala no celular

O mesmo do Desktop (`JoinRequestCards`, `PlayerSlots`, `TrustedPeers`, `StreamPanel`), nos dois temas. Para o Host: aprovar/recusar, reordenar (seletor P1 a P4) e desconectar, e em **Transmissão de tela** a **Qualidade** (Automático / 🏠 Rede local 20 Mbit/s / 🌐 Internet 8 Mbit/s), que também vale para o PC que transmite.

## Compatibilidade

Nenhuma mensagem de sinalização mudou. Novidades só no canal "input" (texto `pointer` e `caps`), que versões antigas ignoram: um PC antigo assistindo a um celular novo só não tem o botão do mouse; um celular novo ignora os textos que não conhece. O protocolo de 16 bytes do controle não mudou.

## O que foi e o que não foi testado

**Testado nesta máquina (Windows):**
- `cargo test --lib`: toda a lógica em Rust, incluindo `ingest.rs` (formato dos quadros, fragmentação TCP, token do soquete local, fila cheia, quadro-chave, controle empacotado), `touch.rs`, `pad_touch.rs`, o serviço de transmissão (permissão do mouse, geração de conexão, perfil LAN/Internet) e o Hub (P1 reservado, `tap`).
- `tests/pointer-map.test.mjs`: o mapeamento do mouse sobre a imagem com faixas pretas e as mensagens.
- `vue-tsc --noEmit`.

**Não testado (sem Android SDK/NDK nem Mac):** a compilação e a execução do código **Kotlin** (`ScreenCaptureService`, `TouchInjectorService`, `ControllerPlugin`), do **Swift** (plugin e extensão ReplayKit) e das funções JNI em Rust (`jni_media`, compiladas só para Android). A latência real, o consentimento do sistema, o áudio interno, a rotação, o comportamento do `dispatchGesture` em cada fabricante e o app em segundo plano no iOS. Espere pequenos ajustes de API na primeira compilação. Roteiro de teste em aparelho:

1. `npm run tauri android init` (uma vez) e `npm run tauri android dev`.
2. Celular + PC na mesma rede: pareie, **📺 Transmitir > 📱 Tela do celular**, aceite no PC e confira imagem, som e atraso.
3. Gire o celular durante a transmissão.
4. Ligue a Acessibilidade e o mouse; clique, arraste e use a roda no player do PC; desligue a permissão com o dedo apertado.
5. Entre com dois outros celulares no Hub; ligue **Os botões dos outros jogadores tocam a tela** e jogue.
6. Feche o player, derrube o Wi-Fi e pare a transmissão pela notificação: nenhum toque pode ficar preso.
