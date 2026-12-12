# Remote Play no celular (v0.5.3)

O celular recebe a transmissão do PC (vídeo e som do jogo) e manda de volta os comandos, pelo toque ou por uma manete ligada a ele. O transmissor é o mesmo do Desktop (v0.4): nada mudou na captura, na codificação nem no formato da conexão.

## Visão geral

```
PC (Windows)                                         Celular (Android / iOS)
┌──────────────────────────────┐   WebRTC (DTLS)    ┌──────────────────────────────────┐
│ captura → H.264 (GPU)  ──────┼── vídeo ─────────► │ WebView: decodificação por        │
│ WASAPI  → Opus estéreo ──────┼── áudio ─────────► │ hardware (MediaCodec/VideoToolbox)│
│                              │                    │ RemotePlayView.vue                │
│ InputRouter → slot P1-P4 ◄───┼── canal "input" ◄──┤ toque / manete nativa / Gamepad   │
│ StreamService (limite taxa)◄─┼── texto "maxBitrate"┤ perfil do menu rápido             │
└──────────────────────────────┘                    └──────────────────────────────────┘
```

| Peça | Arquivo | O que faz |
| --- | --- | --- |
| Tela do Remote Play | `src/views/RemotePlayView.vue` | Vídeo em tela cheia, controle virtual com opacidade, indicador, gesto e botão do menu |
| Menu rápido | `src/components/mobile/RemotePlayMenu.vue` | Opacidade, perfil, som, tema e "Encerrar stream" |
| Receptor WebRTC | `src/composables/useStreamReceiver.ts` | Oferta/resposta, preferência de codec, buffer do perfil, som, reconexão, métricas |
| Regras puras | `src/composables/remotePlay.ts` | Perfis, ordem dos codecs, opacidade, sequência dos pacotes, gesto, nível de latência |
| Preferências | `src/composables/useRemotePlaySettings.ts` | Opacidade, perfil e som salvos no aparelho (`localStorage`) |
| Manete nativa → interface | `src-tauri/src/native_pad.rs`, `src-tauri/src/lib.rs` | Comando `native_pad_forward` e evento `native-pad-input` |
| Limite de taxa | `src-tauri/src/stream/sender.rs`, `src-tauri/src/stream/mod.rs` | `parse_control`, `set_viewer_cap`, `effective_bitrate` |
| Tela cheia nativa | plugin `pta-controller`, comando `immersive` | Android: esconde as barras, desenha sob o notch, tela ligada. iOS: tela ligada |

O player do PC (`StreamPlayer.vue`) não foi alterado. No Desktop, `DashboardView` continua abrindo o mesmo player; o Remote Play só existe com `isMobile`.

## 1. Receptor de mídia

- **Fluxo:** igual ao do PC. Ao tocar em **🎮 Jogar no celular**, `stream_viewer_offer` entrega a oferta, a WebView responde e `stream_viewer_answer` devolve a resposta pela sessão já autenticada pelo Nick#ID.
- **Vídeo:** antes de responder, `setCodecPreferences` ordena os codecs da WebView em **HEVC/H.265 → H.264 (packetization-mode=1) → resto** (`orderVideoCodecs`), sem descartar nenhum. A WebView usa o decodificador de hardware do aparelho quando ele existe (MediaCodec no Android, VideoToolbox no iOS).
  - O transmissor do Desktop envia **H.264**, que todo celular decodifica por hardware. A preferência por HEVC fica pronta para um transmissor futuro que ofereça H.265; hoje ela não muda o codec negociado.
  - O menu rápido mostra o codec recebido e se o decodificador é de hardware (`powerEfficientDecoder` e `decoderImplementation` do `getStats`, quando a WebView informa).
- **Áudio:** Opus estéreo (`preferStereoOpus`, o mesmo do PC).
- **Buffer:** `jitterBufferTarget` segue o perfil (0 ms em "Latência mínima").
- **Som bloqueado:** se a WebView não deixar tocar som sem um toque, a imagem começa sem som e aparece **🔊 Tocar para ativar o som**.
- **Reconexão:** as mesmas regras do PC: 5 tentativas automáticas, 6 s de "instável" antes de reconectar, e imagem parada por 8 s conta como travada.

## 2. Modo Remote Play

### Tela cheia, paisagem, notch

- Paisagem: comando `landscape` do plugin. Agora com contador (`setLandscape` em `useNativePad.ts`): a tela de controle e o Remote Play trocam de lugar sem que o "solta a paisagem" de uma desfaça o pedido da outra.
- Tela cheia: comando novo `immersive`. No Android esconde as barras do sistema (voltam com um deslize da borda), usa `LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES` (Android 9+) para desenhar sob o notch e mantém a tela ligada. No iOS só impede a tela de apagar.
- Áreas seguras: o vídeo usa `object-fit: contain` (a imagem inteira aparece; o notch só cobre faixas pretas). Indicador, botão do menu e menu usam `env(safe-area-inset-*)`. Os botões virtuais já respeitavam as áreas seguras desde a v0.5.2.
- `navigator.wakeLock` (quando existe) cobre o caso em que o celular é o dono da sala e não há sessão de controle.

### Sem manete física

O controle virtual Xbox da v0.5.2 (`TouchController.vue`) fica por cima do vídeo, com a **opacidade** escolhida no menu (15% a 100%, padrão 55%). As cores são as do tema (Modo Escuro ou Modo Claro), e o botão apertado fica com a cor de destaque do tema.

### Com manete física (Bluetooth ou USB-C/OTG)

Os botões virtuais somem. Fica só a imagem e um **indicador discreto** no canto superior esquerdo: ponto colorido (verde até 40 ms, amarelo até 80 ms, vermelho acima), latência estimada, FPS e rede (**LAN**, **Internet** ou **Internet (TURN)**, pelo par de candidatos ICE escolhido). Se a manete desconectar, os botões voltam na hora.

### Por onde vão os comandos

Durante o Remote Play, **tudo** vai pelo canal `input` da transmissão (sem retransmissão, menor atraso), na manete 0:

| Quem comanda | De onde vem o pacote |
| --- | --- |
| Toque | `encodeTouch` (sem a flag de manete física) |
| Manete pelo código nativo | Evento `native-pad-input` do Rust, só enquanto `native_pad_forward(true)` |
| Manete pela Gamepad API | `buildPacket` (sem o plugin, ou sem a sessão de controle ligada) |

- Cada pacote recebe a sequência do Remote Play (`withSeq`), porque o PC descarta pacotes "mais velhos" por manete (`InputRouter::is_stale`).
- Reenvio a cada 100 ms sem mudança; ao abrir o menu, sair, ou com o app em segundo plano, um pacote neutro solta tudo.
- No PC, o canal da transmissão tem prioridade sobre a sessão da sala para o mesmo jogador (`apply_stream_input`, v0.4.4). Por isso o celular continua no **mesmo slot P1-P4**. A sessão da sala continua recebendo a manete nativa como antes: se a WebView pausar, ela assume sozinha depois de 1,5 s.
- Com o celular na sala do PC, o `useFriend` para de mandar pela sessão enquanto o Remote Play está aberto (`streamViewerActive`), como já acontecia com o player do PC.

## 3. Menu rápido

Abre pelo **botão discreto na borda direita** (⋮) ou **deslizando o dedo da borda direita para dentro** (faixa de 24 px, 56 px de deslize, mais horizontal que vertical: `isEdgeSwipe`). Fecha com ✕, tocando fora ou com Esc.

| Item | Efeito |
| --- | --- |
| Opacidade dos botões | 15% a 100%, salva no aparelho |
| Perfil de bitrate/latência | Veja a tabela abaixo |
| 🔊 Som | Liga ou desliga o som do jogo (só no celular) |
| Tema | Modo Escuro / Modo Claro |
| ⏹ Encerrar stream | Sai da transmissão (`stream_viewer_leave`). Dá para voltar pelo painel enquanto o PC transmitir |

| Perfil | Buffer no celular | Limite pedido ao PC |
| --- | --- | --- |
| ⚡ Latência mínima (padrão) | 0 ms | nenhum (taxa da rota: 20 Mbit/s LAN, 8 Mbit/s Internet) |
| ⚖️ Equilibrado | 40 ms | 10 Mbit/s |
| 📶 Rede fraca | 120 ms | 4 Mbit/s |

O limite vai como texto no canal `input` (veja [protocolo.md](protocolo.md#v053-pedidos-em-texto-no-canal-input)). Como o codificador é um só, ele vale para todos que assistem; quem assiste nunca consegue subir a taxa acima da rota.

## Segurança

- **Nada novo exposto na rede.** O pedido de taxa só chega pelo canal `input`, que existe só na conexão WebRTC (DTLS) criada para um amigo já autorizado pelo Nick#ID. É validado (tamanho, tipo, faixa) e limitado a uma mudança a cada 500 ms por amigo. O pior que um amigo consegue é **baixar** a qualidade da transmissão.
- **Comando `native_pad_forward`:** só liga ou desliga um booleano. Os pacotes entregues à interface são os mesmos que já iam para o PC; a interface confere o formato (`nativePacket`) antes de usar.
- **Comando `immersive`:** só mexe na janela do próprio app (barras, notch, tela ligada). A permissão `pta-controller:allow-immersive` só existe no celular (`capabilities/mobile.json` → `pta-controller:default`).
- **Tela de bloqueio:** o Remote Play **não** aparece por cima da tela de bloqueio. Só a tela de controle da v0.5.2 tem esse comportamento.
- **Preferências** (`pta:remote.*` no `localStorage`): só opacidade, perfil e som. Nada sensível.

## Limites conhecidos

- O transmissor do PC envia só H.264. HEVC exigiria um codificador H.265 no PC e suporte da WebView a H.265 em WebRTC.
- Sem compilação nem teste em aparelho nesta etapa (sem SDK/NDK do Android e sem Mac na máquina). O código nativo novo é pequeno (comando `immersive` em Kotlin/Swift) e usa as mesmas APIs que o Modo OLED já usava.
- O iPhone não trava a orientação pelo app: em retrato aparece "Gire o aparelho".
- O celular envia uma manete por vez (a primeira conectada), como na v0.5.2.

## Testes

| Arquivo | O que garante |
| --- | --- |
| `tests/remote-play.test.mjs` | Perfis e pedido no formato do PC; faixa da opacidade e valores salvos quebrados; ordem dos codecs sem perder nenhum; sequência dos pacotes e validação do pacote nativo; gesto da borda; cor do indicador |
| `tests/stream-metrics.test.mjs` | Codec, decodificador e decodificação por hardware lidos do `getStats` |
| `stream::sender::tests::control_messages_are_parsed_and_garbage_ignored` | Pedido válido, sem limite, desconhecido, negativo, grande demais, JSON quebrado e texto enorme |
| `stream::tests::viewer_bitrate_caps_lower_the_shared_rate_and_go_away_when_they_leave` | O menor limite vale para todos, nunca acima da rota, geração antiga ignorada, intervalo mínimo, limite some ao sair |
| `native_pad::tests::forwarding_to_the_ui_is_opt_in_and_serializes_as_expected` | Entrega à interface desligada por padrão e formato do evento |
