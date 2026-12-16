# Remote Play no celular (v0.5.3, revisado na v0.5.4)

O celular recebe a transmissão do PC (vídeo e som do jogo) e manda de volta os comandos, pelo toque ou por uma manete ligada a ele. O transmissor é o mesmo do Desktop (v0.4).

## O que mudou na v0.5.4

| Assunto | Antes (v0.5.3) | Agora (v0.5.4) |
| --- | --- | --- |
| Depois de entrar na sala | A tela de controle abria sozinha | O app fica no **lobby**: o painel da sala mostra **📺 Jogar com a tela** (habilitado quando o PC transmite para o aparelho) e **🎮 Usar só como controle** |
| Tipo de controle | Só Xbox (XInput) | **XInput (Xbox)** ou **D-Input (PS)**, na tela de controle e no menu rápido. Rótulos L1/L2/R1/R2, símbolos △ ○ ✕ □ e cores do layout PlayStation, como na página do controle. A escolha fica salva (`pta.padLayout`) e vale também para a manete física (`native_pad_layout`) |
| Botões virtuais | Tamanho da v0.5.2; Select/Home/Start no meio da tela | Cerca de 15% menores, mesma opacidade; Select, Home e Start no topo, logo abaixo do indicador |
| Celular pela web ligado ao tablet | Os comandos dele ficavam no tablet (não há controle virtual no Android) | Repassados para o PC que transmite, como manetes 4 a 7 do canal `input` (`useRelay`, `Hub::set_relay`) |
| Resolução | A do PC (até 2560 px na LAN) | O celular pede a largura que a tela aproveita (`maxWidth`); acima disso o PC reduz a imagem pela metade |
| Taxa | Fixa por rota, ou o limite do perfil | Também cai sozinha quando a rede do aparelho perde pacotes (RTCP), e volta a subir |
| Sincronia som/imagem | O navegador segurava a imagem para acompanhar o som | Grupos de mídia separados: a imagem sai assim que é decodificada |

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

## Latência e FPS (v0.5.4)

No teste em LAN (um PC transmitindo para um notebook e um tablet) o atraso estava alto e o tablet ficava em ~10 FPS enquanto o notebook recebia ~30 FPS da mesma transmissão. Como a imagem é codificada uma vez só, a diferença entre os dois estava no caminho de cada aparelho (rede e decodificação), e o teto de ~30 FPS estava na captura do PC. As causas encontradas no código e as correções:

| Etapa | Causa | Correção | Onde |
| --- | --- | --- | --- |
| Rede | Taxa fixa de 20 Mbit/s por aparelho na LAN, sem reagir à perda. No Wi-Fi do tablet os pacotes acumulavam no roteador (atraso) e se perdiam | A perda relatada pelo receptor (RTCP Receiver Report) corta a taxa e ela sobe aos poucos quando a rede melhora | `stream/congestion.rs` (`LossController`), `stream/sender.rs` |
| Rede | Cada perda pedia um quadro-chave (PLI). Quadros-chave grandes em rajada causavam mais perda e mais pedidos: o vídeo vivia de quadros-chave (poucos FPS) | Um quadro-chave a cada 500 ms no máximo, sem perder pedidos (`KeyframeGate`). Buffer de taxa (VBV) de 3 quadros: o quadro-chave não sai muito maior que os outros. Quadro-chave periódico a cada 4 s, não 2 s | `congestion.rs`, `encoder_win.rs`, `media.rs` |
| Decodificação | Um tablet recebia até 2560 px | O Remote Play pede a largura da própria tela (`maxWidth`); acima dela o PC reduz pela metade. Vale a menor entre todos, nunca acima da rota | `remotePlay.ts`, `sender.rs`, `mod.rs`, `media.rs` |
| Fila | Com o codificador ocupado, a captura descartava o quadro **novo** e o codificador recebia o velho, com um quadro de atraso a mais | Caixa de um lugar: o quadro novo substitui o que esperava | `stream/mailbox.rs`, `media.rs` |
| Captura | A conversão BGRA → NV12 rodava numa thread só, por pixel; em 1080p na CPU de um notebook ela limitava os FPS de quem transmite | Conversão em faixas de linhas, em até 4 threads, com o mesmo resultado | `stream/convert.rs` |
| Exibição | Vídeo e som no mesmo grupo de mídia: o navegador segurava a imagem até o som correspondente sair do buffer de áudio | Grupos separados (`pta-screen` e `pta-audio`) | `media.rs` |
| Exibição | O controle virtual por cima do vídeo era redesenhado junto | Camada isolada (`contain`, `will-change`) | `RemotePlayView.vue` |

O que continua igual: `jitterBufferTarget` 0 no perfil "Latência mínima", decodificação por hardware (H.264) e o canal `input` sem retransmissão.

**Diagnóstico e perfil 🐢 Aparelho leve (v0.5.8).** O menu rápido (⋮ ou deslizar da borda direita) tem a seção **Diagnóstico**:

| Linha | O que é | Se estiver ruim |
| --- | --- | --- |
| Chegando | Quadros por segundo que chegam pela rede (`framesReceived`) | Abaixo do FPS do PC: rede ou PC que transmite |
| Decodificados | Quadros por segundo decodificados (`framesDecoded`) | Abaixo de "Chegando": o decodificador do aparelho não aguenta |
| Na tela | Quadros por segundo exibidos (`framesPerSecond`) | Abaixo de "Decodificados": a tela descarta quadros |
| Rede (ida e volta) | `currentRoundTripTime` do par ICE | Acima de 30 ms na LAN: Wi-Fi |
| Buffer | Espera média no buffer de recepção | Acima de 40 ms: a rede está entregando em rajadas |
| Decodificação | Tempo médio por quadro | Acima de 16 ms: não cabe em 60 FPS |
| Perdidos (1 s) | Pacotes perdidos e quadros descartados no último segundo | Qualquer número acima de 0 com frequência |

Embaixo, uma frase diz onde está o gargalo (`bottleneck` em `streamMetrics.ts`). Se for o decodificador, use o perfil **🐢 Aparelho leve**: imagem de até 1280 px (o PC reduz por fatores inteiros, então 1920 px vira 960 px), 8 Mbit/s e nenhum buffer extra.

**Wi-Fi do tablet (v0.5.7).** Num teste da v0.5.6 o tablet voltou a mostrar ping alto e ~10 FPS ao assistir ao notebook. Quem só assiste não segurava trava de Wi-Fi (o modo controle e a captura de tela seguravam). Agora, enquanto o Remote Play está aberto, o `ControllerPlugin` (comando `immersive`) segura `WifiLock` de alto desempenho e, no Android 10+, de baixa latência, e solta ao sair. Não foi medido num aparelho; se continuar ruim, a causa pode ser a decodificação da WebView ou a rede, e o passo seguinte é olhar `chrome://webrtc-internals` pelo `chrome://inspect`. Detalhes em [historico.md](historico.md#v057-correção-do-apk-de-release-leitor-de-qr-code-fechava-o-app-e-wi-fi-sem-economia-ao-assistir).

**Não medido nesta etapa:** o ganho real em FPS e ms depende de testar nos aparelhos (tablet, notebook, PC). O indicador do Remote Play e as métricas do PC (F2) mostram FPS, atraso e perda; o painel do PC mostra "rede: até N Mbit/s" quando a taxa automática está agindo.

## Celulares pela web no aparelho que assiste (v0.5.4)

Um celular sem o app abre a página do controle do tablet (ou do PC) que está assistindo e joga no PC que transmite:

1. No tablet, **Conectar Controle Celular** mostra o QR Code; o celular entra como P1-P4 **do tablet**.
2. Com o Remote Play aberto (ou o player do PC aberto e não minimizado), o tablet liga o repasse (`controllers_relay(true)`). O slot do celular fica sem controle virtual local e aparece como "repassado".
3. Cada pacote do celular chega à interface pelo evento `relay-input` e sai pelo canal `input` como manete 4 a 7. O PC que transmite dá a ele um slot próprio, `Tablet#1234 📱1`.
4. Ao minimizar, encerrar ou cair, o repasse desliga: o PC que transmite recebe um pacote neutro e o celular volta a ser um controle do tablet.

Só celulares pareados pela página do controle (QR Code ou código) são repassados. Amigos por Nick#ID e manetes que chegaram por outra transmissão nunca são, para não criar laços nem transformar o aparelho em ponte de comandos para um terceiro.

## Testes

| Arquivo | O que garante |
| --- | --- |
| `tests/remote-play.test.mjs` | Perfis e pedido no formato do PC; faixa da opacidade e valores salvos quebrados; ordem dos codecs sem perder nenhum; sequência dos pacotes e validação do pacote nativo; gesto da borda; cor do indicador; (v0.5.4) largura máxima da tela e o pedido `maxWidth` |
| `tests/pad-layout.test.mjs` (v0.5.4) | D-Input liga só o bit 1 das flags, mantém a flag física, volta ao XInput sem resto; valor salvo inválido vira XInput; rótulos L1/L2 |
| `tests/relay.test.mjs` (v0.5.4) | Slot 1-4 vira manete 4-7; pacote do evento fora do formato é descartado; reenvio a cada 100 ms e sequência por celular; neutro para de sair depois de 3 vezes; "soltar tudo" mantém o modo |
| `controllers::tests::relay_*` (v0.5.4) | Só celulares QR/código são repassados; amigos e manetes de transmissão ficam no controle local; repasse desligado devolve os controles e solta tudo do outro lado; pacote repassado já sanitizado; troca de modo sem criar controle local |
| `stream::sender::tests::relayed_phones_of_the_viewer_get_their_own_slots`, `max_width_requests_are_clamped_and_garbage_ignored` (v0.5.4) | Manetes 4-7 ganham slots próprios e a sala continua com 4; manete 8 em diante é ignorada; `maxWidth` limitado e texto de controle desconhecido ignorado |
| `stream::congestion::tests` (v0.5.4) | A taxa cai com perda, nunca abaixo do mínimo, sobe aos poucos até a rota; quadros-chave limitados sem perder pedidos |
| `stream::mailbox::tests`, `stream::convert::tests::parallel_*`, `stream::media::tests` (v0.5.4) | O quadro novo substitui o velho; conversão em várias threads igual à de uma; vídeo e som em grupos separados; largura nunca acima da rota; VBV de poucos quadros |
| `tests/stream-metrics.test.mjs` | Codec, decodificador e decodificação por hardware lidos do `getStats` |
| `stream::sender::tests::control_messages_are_parsed_and_garbage_ignored` | Pedido válido, sem limite, desconhecido, negativo, grande demais, JSON quebrado e texto enorme |
| `stream::tests::viewer_bitrate_caps_lower_the_shared_rate_and_go_away_when_they_leave` | O menor limite vale para todos, nunca acima da rota, geração antiga ignorada, intervalo mínimo, limite some ao sair |
| `native_pad::tests::forwarding_to_the_ui_is_opt_in_and_serializes_as_expected` | Entrega à interface desligada por padrão e formato do evento |
