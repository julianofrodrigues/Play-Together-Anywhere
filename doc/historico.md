# Histórico

## v0.6.0: som só da janela, sem o Discord, e a TV pelo navegador

Versão `0.6.0` nos arquivos do projeto (`package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `Cargo.lock`, `tauri.conf.json`, plugin `pta-controller`). Muda o Rust (PC e app), a interface, o plugin Android e acrescenta a página da TV. O protocolo entre aparelhos não mudou: versões 0.5.x conversam com a 0.6.0. As novidades valem no aparelho que **transmite**.

### Pedido

1. Quem transmite e conversa pelo Discord mandava a voz dos amigos de volta para eles (o PC capturava todo o som do sistema). Pedido: mandar só o som da janela transmitida; na tela inteira, não precisa.
2. Transmitir para a TV da casa na mesma rede, sem Miracast, por uma página fácil de digitar no navegador da TV, com o menor atraso possível, funcionando em TVs novas e antigas (o app escolhe a melhor rota).
3. Valer no celular também, documentar tudo e testar, principalmente a segurança.

### O que foi feito

**Som** ([som.md](som.md)):
- Etapa **3. Som** em **📺 Transmitir**: 🎯 só o som da janela (padrão numa janela), 🎮 som de outro app, 🔇 som do PC sem alguns apps (padrão na tela inteira, lista editável com `Discord.exe`) e 🔊 som do PC inteiro.
- Captura por *process loopback* do Windows (`audio_win.rs`), sem driver, a partir do Windows 10 2004. Sem suporte, a transmissão fica muda e avisa, em vez de mandar o som de tudo.
- Android: **Tirar do som os apps de conversa** (Discord, WhatsApp, Telegram, Skype, Zoom, Teams), por `excludeUid`.

**TV** ([tv.md](tv.md)):
- Página `http://<ip-do-PC>:47800/tv`, painel **📺 TV** no app com o endereço, o cartão **Aceitar/Recusar** com código de 4 dígitos e a lista de TVs.
- Duas rotas escolhidas pela página: WebRTC (H.264 + Opus) e compatível (fMP4 + AAC por MSE). Troca sozinha para a compatível se o WebRTC não mostrar imagem em 8 s.
- A TV aprovada aparece em **Para quem** como um amigo. Pode assistir sozinha. Se a transmissão já estiver no ar, entra sozinha ao ser aceita.

**Inviável ou fora do escopo:**
- **Separar "som do PC" de "som recebido pela rede":** o Windows não tem essa informação. A saída foi escolher o app.
- **Miracast de verdade:** exige Wi-Fi Direct e a pilha do Windows, que só transmite a tela inteira com o som dela. A página da TV cobre o caso.
- **Excluir vários apps ao mesmo tempo no PC:** o Windows exclui uma árvore de processos por captura. O PC exclui o primeiro app aberto da lista.
- **Rota HLS para navegadores sem WebRTC e sem MSE:** 2 a 6 s de atraso. Ficou de fora.
- **Som na rota MSE com o celular transmitindo:** o celular não tem o codificador AAC do Windows. A rota WebRTC leva som normalmente.

### Bug encontrado nos testes

O primeiro `cargo test` parou com `STATUS_HEAP_CORRUPTION` no teste do *process loopback*. Isolando passo a passo, a memória já estava corrompida logo depois da ativação (`ActivateAudioInterfaceAsync`), antes do `Initialize`, com qualquer processo como alvo. Causa: o Windows libera o bloco de parâmetros da ativação (`pBlobData` do `PROPVARIANT`), e ele apontava para a pilha. Corrigido pondo os parâmetros num bloco do heap do COM (`CoTaskMemAlloc`), que o app nunca libera por conta própria. Depois da correção, o teste abre a captura incluindo e excluindo, no próprio processo e em outro, e captura 300 ms sem erro. De quebra, o cliente de áudio passou a ser liberado antes do evento dele, e o `IAgileObject` repetido saiu do `#[implement]` (o windows-rs já faz o objeto ágil).

### Segurança revisada

- TV: só rede local e mesma origem no `/tv/ws`; código nos dois lados; limites de pedidos (3, um por endereço, 2 min) e de TVs (4); TV só assiste (ofertas, "parar", manetes e mouse dela são descartados); nome limpo; token de retomada de 256 bits guardado só como SHA-256, comparado sem atalho de tempo, apagado ao desconectar; CSP da página sem script inline; mensagens de até 80 KB.
- Som: nomes de app validados no Rust (só o nome do executável, sem caminho nem caracteres de controle, até 8 na lista); o plugin Android aceita só nomes de pacote válidos (até 16) e não pede a permissão de ver todos os apps.
- **Risco aceito e documentado:** na rota MSE, a mídia vai sem criptografia na rede local.

### Build

- **APKs de release** (`scripts\build-apk.ps1 -Targets aarch64,armv7`): `Play-Together-Anywhere_0.6.0_arm64-v8a.apk` (28,8 MB) e `Play-Together-Anywhere_0.6.0_armeabi-v7a.apk` (22,8 MB), assinados e conferidos, em `release\v0.6.0\android\` com `SHA256SUMS.txt`.
- **Instaladores do PC:** gerados pelo usuário (`npm run tauri build` e, para o pacote de release, `scripts\package-release.ps1`).
- Testes desta versão: [testes.md](testes.md#v060-som-por-app-tv-pelo-navegador).

### O que falta confirmar num aparelho

1. **Som só da janela:** transmita um jogo em janela com o Discord numa chamada. Quem assiste ouve o jogo e não ouve a chamada. Troque para **Som do PC inteiro** e confira que a chamada volta (é o comportamento antigo).
2. **Tela inteira sem o Discord:** transmita a tela inteira com **Som do PC sem alguns apps** e o Discord aberto; feche e abra o Discord durante a transmissão (em até 2 s ele volta a ser excluído).
3. **TV LG:** abra o endereço do painel **📺 TV** no navegador da TV, aceite o código, transmita só para a TV. Veja a linha de diagnóstico da página (rota, resolução). Teste também `?modo=mse`.
4. **Android:** transmita a tela do celular com o Discord aberto e a opção de apps de conversa marcada.

## v0.5.8: voltar à sala com o controle da tela funcionando, diagnóstico do Remote Play e perfil para aparelho leve

Versão `0.5.8` nos mesmos arquivos da 0.5.7. Muda o Rust (PC e app) e a interface do Remote Play. O protocolo não mudou: versões 0.5.x conversam com a 0.5.8, mas a correção do controle vale só com **o PC que transmite** na 0.5.8.

### Relato

Teste da 0.5.7 (app no tablet, PC na 0.5.6): os leitores de QR Code funcionaram e o Remote Play melhorou. Ao sair da sala e voltar, a imagem voltava, mas o **controle da tela** do tablet não mexia mais no jogo.

### Causa (pelo código)

O tablet que assiste e também é jogador da sala tem dois caminhos para o mesmo slot: a sessão da sala e o canal "input" da transmissão. O `InputRouter` (`stream/sender.rs`) guardava o **número da conexão** da sala no momento em que a transmissão abria. Ao sair e voltar (ou numa reconexão do Wi-Fi), a sala dá **uma conexão nova** ao mesmo aparelho (o `client_id` é o mesmo). Se a conexão antiga ficasse guardada, os toques iam para ela, e o `Hub` descarta em silêncio pacotes de conexões que não existem.

Duas corridas de reconexão também deixavam o tablet sem o convite certo quando a sessão nova entrava **antes** de a antiga cair (o normal quando o Wi-Fi pisca, porque a antiga só cai depois):
- **No PC que transmite** (`StreamService::unregister`): o `register` da sessão nova não achava ninguém em "away", e a antiga, ao cair, punha o amigo em "away" para sempre. Ele não era convidado de novo.
- **No aparelho que assiste** (`StreamService::on_offer`): a oferta pela sessão nova era recusada como "o amigo já está assistindo outra transmissão", porque a transmissão aberta ainda apontava para a sessão antiga.

Não foi reproduzido no aparelho; os testes automáticos reproduzem os dois primeiros casos (abaixo).

### Correção

- `controllers.rs`: `Hub::conn_of(client_id)` e `Hub::client_of(conn)`.
- `stream/sender.rs` (`InputRouter`): guarda o `client_id` do aparelho na sala e procura a conexão atual a cada pacote. Fora da sala (saiu ou reconectando), a manete 1 ganha um slot provisório com o nome dele, como quem só assiste. Quando ele volta, o provisório sai (sem jogador fantasma).
- `stream/mod.rs` (`unregister`): se o mesmo amigo já tem uma sessão nova, o convite vai direto para ela.
- `stream/mod.rs` (`on_offer`): oferta da mesma transmissão pela sessão nova do mesmo amigo assume a transmissão aberta (e reabre o player se ele estava assistindo). Outro amigo continua sendo recusado.

### Revisão antes de publicar

- **Segredos:** nenhum nos arquivos versionados nem no histórico do Git (procurados: a senha da chave do Android, chaves privadas, tokens). `keystore.properties` e `*.jks` estão no `.gitignore` (o da raiz e o de `src-tauri/gen/android/`), e a chave fica em `%USERPROFILE%\.android-keys\`, fora do projeto.
- **`.gitignore`:** passa a ignorar `procs.txt` e as sobras `_*.txt` / `_*.log` da raiz. O `procs.txt` (lista de processos de uma sessão de desenvolvimento) estava versionado desde a v0.5.5 e saiu do repositório (`git rm --cached`; o arquivo local continua).
- **`on_offer` endurecido:** a oferta só assume a transmissão aberta se a sessão antiga ainda existir **e** tiver a mesma chave pública. Antes, uma sessão antiga já removida contava como "mesmo amigo".
- README: tamanho real dos APKs (28,5 MB e 22,5 MB) e contagem de testes atualizados.
- **`scripts/build-apk.ps1`:** escolhia os APKs pela hora do arquivo (criados a partir de 1 minuto antes do build). Quando o Gradle considerava um deles atualizado e não o refazia, ele ficava fora da pasta (aconteceu com o `arm64-v8a` ao gerar de novo). Agora escolhe pelas arquiteturas pedidas e para com erro se faltar alguma. APKs da 0.5.8 refeitos com o endurecimento do `on_offer` e copiados com `scripts\collect-apk.ps1` (assinatura conferida nos dois).

### Latência e FPS: medir antes de mexer

- **Diagnóstico no menu rápido do Remote Play** (`RemotePlayMenu.vue`, `streamMetrics.ts`): quadros que **chegam**, que são **decodificados** e que vão **para a tela** por segundo, ida e volta da rede, buffer, tempo de decodificação por quadro, pacotes e quadros perdidos, e uma frase dizendo onde está o gargalo (`bottleneck`): decodificador, tela, rede ou nada. Substitui o `chrome://webrtc-internals` para o primeiro diagnóstico.
- **Perfil 🐢 Aparelho leve** (`remotePlay.ts`): imagem de até 1280 px, 8 Mbit/s, sem buffer extra. Para tablets cujo decodificador não aguenta 1080p60. O PC reduz por fatores inteiros, então uma tela de 1920 px vira 960 px.

**O que ficou para depois dos números** (sem código nesta versão, porque cada um é grande e só vale se a medição apontar para ele):

| Se o diagnóstico mostrar | Próximo passo |
| --- | --- |
| "Chegando" abaixo do FPS do PC, com rede boa | Limite no PC que transmite: conversão de cor na GPU (D3D11 Video Processor) em vez da CPU (`convert.rs`) |
| Perda de pacotes em rajada ao entrar quadro-chave | Intra-refresh no codificador (sem quadros-chave grandes) |
| "Decodificados" abaixo de "Chegando" mesmo no 🐢 Aparelho leve | Decodificador nativo no Android (`MediaCodec` + `SurfaceView`), fora da WebView |
| Rede (ida e volta) acima de 30 ms na LAN | Wi-Fi: 5 GHz, perto do roteador, PC no cabo |

## v0.5.7: correção do APK de release (leitor de QR Code fechava o app) e Wi-Fi sem economia ao assistir

Versão `0.5.7` nos mesmos arquivos da 0.5.6. Nenhuma mudança no protocolo, no Rust nem na interface: só o empacotamento do APK de release e uma trava de Wi-Fi no plugin nativo. Versões 0.5.x conversam com a 0.5.7.

### Relato (teste da v0.5.6 num tablet de 32 bits, `armeabi-v7a`)

- Todos os leitores de QR Code derrubavam o app: **Modo controle → escanear** e **Entrar na sala → ler QR Code do convite**.
- Assistir à transmissão do notebook no tablet: ping muito alto e ~10 FPS. Tablet transmitindo para o PC: bom.
- O PC (Desktop) funcionou.

### Diagnóstico

Sem aparelho ligado ao PC (`adb devices` vazio), não houve `logcat`. A análise é pelo código e pelo histórico. Isto é o que se sabe e o que é hipótese:

| Fato | Origem |
| --- | --- |
| Até a v0.5.5 os testes no celular usaram o APK de **depuração** (~1 GB). A v0.5.6 foi a primeira a gerar o APK de **release** (`scripts/build-apk.ps1`). | [mobile.md](mobile.md), [testes.md](testes.md) |
| O release liga o **R8** (`optimization { enable = true }` em `gen/android/app/build.gradle.kts`): renomeia e remove classes que nenhum código chama direto. O `proguard-rules.pro` do app estava só com comentários, e o `consumer-rules.pro` do plugin mantinha só `PadBridge` e `ControllerPlugin`. | arquivos do projeto |
| Os plugins do Tauri são carregados **por reflexão** (o Rust passa o nome da classe), os argumentos dos comandos são lidos por **Jackson** (campos e genéricos, precisam do atributo `Signature`) e a ponte com o Rust é **JNI** por nome. É o tipo de código que o R8 quebra sem regras. `ScreenBridge` (captura de tela) não estava nas regras. | `tauri-plugin-barcode-scanner` 2.5.3, `ScreenBridge.kt` |
| A etapa final do R8 nunca tinha terminado numa máquina de teste antes ([testes.md](testes.md)): o release nunca tinha sido aberto num aparelho antes desta rodada. | [testes.md](testes.md) |
| Os dois leitores de QR Code usam o mesmo plugin (`@tauri-apps/plugin-barcode-scanner`); os dois falharem juntos aponta para uma causa comum no plugin, e não para cada tela. | `useInviteIntake.ts`, `usePadLink.ts` |

**Hipótese principal (não confirmada por `logcat`):** o R8 do release quebrou o plugin do leitor de QR Code. Não é problema dos 32 bits: o mesmo código nativo roda nas duas arquiteturas e o desktop e a transmissão tablet → PC (que usa só Rust) funcionam.

**FPS e ping ao assistir:** o player no celular é a WebView (decodificação H.264 do sistema); o Rust só faz a sinalização. Nada no código de recepção mudou entre a v0.5.5 e a v0.5.6. O que existe de diferente é que **quem só assiste não segura nenhuma trava de Wi-Fi**: o `PadSessionService` (modo controle) e o `ScreenCaptureService` (transmitir) seguram, o Remote Play não. Com a tela ligada o Android 10+ costuma poupar menos, mas em tablets o rádio ainda entra em economia entre os beacons do roteador, e o vídeo chega em rajadas (ping alto, poucos quadros por segundo). **Também não medido:** o ganho depende do aparelho. A v0.5.4 já tinha corrigido a parte do PC (quadros-chave, VBV, conversão), e essa correção tampouco foi medida em aparelhos ([remote-play.md](remote-play.md#latência-e-fps-v054)).

### Correção

- `gen/android/app/build.gradle.kts`: **R8 desligado no release** (`enable = false`). O código Java/Kotlin do app é pequeno perto das bibliotecas nativas, que seguem otimizadas pelo Cargo (`lto`, `opt-level`, `strip`). O custo é o tamanho do APK (números em [mobile.md](mobile.md#apk-de-release-leve-e-assinado-v056)). É a escolha segura: um release que funciona vale mais que alguns MB.
- `gen/android/app/proguard-rules.pro`: regras prontas para religar o R8 depois (mantém `app.tauri.**`, os pacotes dos plugins, Jackson, os atributos `Signature`/anotações e todo método `native`).
- `plugins/pta-controller/android/consumer-rules.pro`: mantém o pacote `app.tauri.ptacontroller.**` inteiro (antes só `PadBridge` e `ControllerPlugin`; `ScreenBridge` ficava de fora).
- `ControllerPlugin.kt` (`setStreamWifi`, ligado ao comando `immersive` do Remote Play): enquanto o Remote Play está aberto, segura `WifiLock` de alto desempenho e, no Android 10+, de baixa latência. Solta ao sair, ao encerrar a sessão e ao destruir a atividade (`stopSession` → `applyImmersive(false)`). Sem permissão nova (`WAKE_LOCK` e `ACCESS_WIFI_STATE` já estavam no manifesto).

### O que falta confirmar num aparelho

- Abrir **Modo controle → escanear** e **ler QR Code do convite** no APK `armeabi-v7a` e no `arm64-v8a`.
- Assistir ao PC pelo Remote Play e comparar FPS e latência com a v0.5.6. Se o ping alto continuar, o próximo passo é capturar `adb logcat` e o `chrome://webrtc-internals` da WebView (`chrome://inspect`) com o APK de depuração: a causa pode ser a rede ou a decodificação, e não dá para decidir só pelo código.
- Se o leitor de QR Code ainda fechar o app: `adb logcat -b crash` mostra a exceção.

## v0.5.6: modo controle direto, mouse estável no tablet, APK leve e ícone no Windows

Versão `0.5.6` em `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `Cargo.lock`, `tauri.conf.json` e no plugin `pta-controller`. Nenhum comportamento antigo mudou: a sala de um amigo, a página do controle no navegador, o Remote Play e o protocolo continuam iguais. Versões 0.5.x conversam com a 0.5.6.

### Ícone do atalho no Windows

**Sintoma:** num PC o atalho mostrava o ícone novo; em outro, o ícone padrão do Tauri.

**Causa:** não era a configuração. O `icon.ico` tem os 6 tamanhos (16 a 256 px). Mas (1) `scripts/package-release.ps1` copiava para `release\v<versão>\` **todos** os instaladores de `src-tauri\target\release\bundle\`, da 0.2.0 até a atual, e o README mandava baixar o da 0.4.4, ainda com o ícone padrão; e (2) instalando por cima de uma versão antiga (mesmo caminho do `.exe`), o Windows mantém o ícone do atalho no cache.

**Correção:**
- `package-release.ps1` copia só os instaladores da versão do `tauri.conf.json` e apaga de `release\v<versão>\` os de outras versões que tenham sobrado.
- Correção no mesmo script: o `SHA256SUMS.txt` nunca era gerado (`Get-ChildItem $out -Exclude …` sem curinga não lista nada no PowerShell 5.1). Conferido numa cópia isolada com instaladores de três versões.
- `src-tauri/windows/installer-hooks.nsh` (`bundle.windows.nsis.installerHooks`): depois de instalar, `SHChangeNotify(SHCNE_ASSOCCHANGED)` e `ie4uinit.exe -show` fazem o Explorer recarregar os ícones. `installerIcon` aponta para o mesmo `icon.ico`.
- README: links de download da 0.5.6.

### Mouse do PC no tablet (rede local): atraso e quedas

Diagnóstico e números em [mobile-host.md](mobile-host.md#v056-atraso-alto-e-quedas-na-rede-local-diagnóstico-e-correção). Em resumo:
- `ScreenCaptureService` segura `WifiLock` (alto desempenho e, no Android 10+, baixa latência) enquanto transmite. Sem isso, com o jogo na frente, o Wi-Fi entrava em economia de energia.
- `TouchInjectorService`: o trecho do arrastar dura 16 ms (andando) ou 48 ms (parado), em vez de crescer até 80 ms. Clique, toque longo e arrastar continuam com a mesma lógica.
- `caps` a cada 1 s (`sender.rs`, `CAPS_INTERVAL`), em vez de 2 s.
- Sem log por lote de toques no `ControllerPlugin.touch`.

### Modo controle direto (scan próprio, sem conta nem sala)

- **Rust** `pad_link.rs`: lê o QR Code do PC, conecta ao `/ws` como a página do navegador, mantém o último estado a cada 1 s, reconecta pela chave de retomada, recebe `slot`/`mode`/`kicked`, e dá prioridade à manete física nativa. Comandos `pad_link_connect`, `pad_link_input`, `pad_link_leave`, `pad_link_status` e evento `pad-link-status`.
- **Frontend** `DirectController.vue` (painel **🎮 Modo controle**, na tela de boas-vindas e no painel, só no celular), `usePadLink.ts`, `padLinkQr.ts`. A tela de controle é a mesma `ControllerView.vue`, com a propriedade `direct` (muda o comando de envio e o texto do botão de saída).
- **Sessão de controle compartilhada** (`holdControllerSession`): a sala do amigo e o modo direto não desligam o Foreground Service um do outro. Para a sala, o comportamento é o mesmo de antes.
- Detalhes e regras de segurança: [controles.md](controles.md#modo-controle-direto-no-app-v056).

### APK de release leve

- `scripts/build-apk.ps1`: release, `--split-per-abi`, alvos `aarch64` e `armv7` por padrão, assinatura e cópia para `release\v<versão>\android\` com `SHA256SUMS.txt`.
- `gen/android/app/build.gradle.kts`: `signingConfig` de release lido de `keystore.properties` (fora do Git). Sem o arquivo, nada muda.
- O APK de ~1 GB era o de depuração (símbolos, sem otimização, 4 arquiteturas). Explicação em [mobile.md](mobile.md#apk-de-release-leve-e-assinado-v056).

### Testes

- `cargo test --lib`: 7 testes novos em `pad_link.rs`, dois deles de ponta a ponta com o servidor real do PC (`LocalServer` + `MockBackend`): entrar só com o QR Code, botões no controle virtual, prioridade da manete física, desconectar pelo PC, QR Code vencido, sair libera o slot.
- `tests/pad-link.test.mjs`: reconhecimento do QR Code e conversão do status para a tela de controle.
- Resultados em [testes.md](testes.md).

## v0.5.5: celular Host (Etapa 5.4), 4º jogador de fora, abertura direta em D-Input e tema Claro do controle no app

Versão `0.5.5` em `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `Cargo.lock`, `tauri.conf.json` e no plugin `pta-controller`. O build e o `git push` são feitos pelo mantenedor.

### Identidade visual: ícone, logotipo e marca sem cabeçalho

- **Ícone do app** (PC, Android e iOS): gerado com `tauri icon` a partir de `src-tauri/icons/source/app-icon.png`, que é o recorte do logotipo vermelho com o nome. Os ícones provisórios saíram. `tauri.conf.json` passou a listar também `128x128@2x.png` e `icon.icns`. No Android, o ícone adaptativo (`mipmap-anydpi-v26`) que o comando cria foi removido, porque desenhava fundo branco por cima do PNG.
- **Logotipo no painel:** vermelho no tema Escuro e verde no Claro (`src/assets/brand/`), ao lado do nome do app, num selo de 44 px sem sombra. A troca é feita pelo `useTheme()`. A primeira versão escondia uma das imagens com `:global()` num `<style scoped>`, o Vue descartava a regra e as duas ficavam invisíveis. É a mesma armadilha descrita em [temas.md](temas.md#armadilha-global-em-style-scoped-v055).
- **Sem cabeçalho:** a marca e o botão de tema continuam na primeira linha do painel, no PC e no celular, mas sem `<header>` e com 24 px de distância extra do topo. Uma tentativa de compactar o painel do PC e levar a marca para o meio da tela foi desfeita a pedido do mantenedor.
- **Nick comprido no PC:** o nick fica numa linha só, com a fonte diminuindo conforme a largura do cartão (cabem os 20 caracteres). O `#ID` desce para a linha de baixo quando os dois não cabem juntos.
- **README:** o logotipo aparece no topo, a partir de `doc/img/logo.png`.
- **`.gitignore`:** entraram `IMGS Play Remote Together/` (as imagens originais) e `node.*.txt` (logs soltos de testes).

### Etapa 5.4: o celular como Host (detalhes em [mobile-host.md](mobile-host.md))

- **Transmitir a tela e o som internos do celular.** Android: `MediaProjection` + `AudioPlaybackCapture` num Foreground Service, `MediaCodec` H.264 por hardware, mídia entregue ao Rust por JNI. iOS: extensão `ReplayKit` com `VideoToolbox`, mídia entregue por soquete local com token. Rust: novo `stream/ingest.rs` e `CaptureSource::Device`; as mesmas trilhas WebRTC, taxa automática e quadro-chave do Desktop.
- **Mouse do PC como dedo** (`stream/touch.rs`, `pointerMap.ts`, `StreamPlayer.vue`, `TouchInjectorService.kt`): clique, arrastar e roda tocam a tela do celular, com mapeamento exato sobre a imagem (faixas pretas descontadas). Desligado por padrão, um amigo por vez, dedos soltos ao sair/cair/revogar.
- **Hub Multi-Controles** (`pad_touch.rs`, `controllers.rs`, `HubPanel.vue`): P1 reservado ao Host, botões e analógicos dos outros jogadores viram toques na tela do Host, layout próprio em `pad-touch.json`.
- **Qualidade LAN x Internet** escolhida pelo dono (`stream_profile`), no celular e no PC.
- **Visual do celular de volta ao antigo.** A tela inicial compacta com abas (Início, Jogadores, Sala, Transmissão) e os tamanhos reduzidos foram removidos: `src/styles/mobile.css` voltou ao estado do commit anterior e `DashboardView.vue` perdeu abas e páginas. Ficaram só as funções novas (Hub, painel da transmissão, Acessibilidade).
- **Diagnóstico do mouse do PC no Android.** O painel da transmissão passou a mostrar, além dos toques recebidos do PC, o resultado real de cada gesto no Android (enviados, concluídos, cancelados e recusados, e o último problema). Isso separa "o Android não executou" de "o toque nem chegou". `TouchInjectorService.Stats`, comando `access` e `StreamPanel.vue`.
- **Correção no executor de toques:** quando o Android recusava um gesto, o dedo que estava terminando ficava preso e os próximos toques com o mesmo id eram ignorados. Agora ele é liberado na recusa.
- **Compatibilidade:** só o canal "input" ganhou texto (`pointer`, `caps`); o resto não mudou. Desktop: nenhuma tela ou comando mudou de comportamento sem a fonte `Device`.
- **Testes:** `cargo test --lib` e `vue-tsc` no Windows. Kotlin, Swift e JNI **não foram compilados** (sem Android SDK/NDK e sem Mac).

A primeira correção (DS4 quando o XInput está cheio) vale só no PC que transmite. A abertura direta em D-Input precisa da versão nova no PC que transmite **e** no app do aparelho; a página web vem do PC que transmite. Versões antigas ignoram os campos novos (`mode` no `welcome`, `reason`) e continuam funcionando como antes.

### Abertura direta em D-Input (página web e app)

**Antes:** com o XInput cheio, o PC dava um DS4 ao jogador, mas a página web e o app continuavam mostrando o controle XInput (A B X Y, LB/LT) e mandando pacotes XInput. O painel também mostrava "XInput (Xbox)" com um aviso.

**Agora** (`controllers.rs`, `server.rs`, `auth.rs`, `friend.rs`, `controller.js`, `usePadLayout.ts`, `useFriend.ts`):

- O modo do aparelho no hub passa a ser D-Input quando o PC escolhe o DS4 (`Device::settle_mode`). O `welcome` leva `mode` e `reason: "xinputFull"`, então o controle **já abre** em D-Input. Se o XInput enche depois (troca de slot ou de modo, fim do repasse), vai uma mensagem `mode` com o mesmo motivo.
- A página web e o app aplicam o modo do PC sem mexer na preferência salva. Ao reconectar, a página pede a preferência de novo; ao sair da sala, o app volta a ela.
- Trocar para XInput à mão com o XInput ainda cheio: o PC mantém o DS4 e repete o aviso (no máximo 1 por segundo), e o controle volta ao D-Input. Com vaga, a troca é atendida (`reason: "xinputRestored"`).
- Uma troca com o XInput ainda cheio mantém o DS4 do slot em vez de desconectar e reconectar.
- Clientes que não entendem o aviso (PC amigo, player de transmissão, versões antigas) ficam no DS4 sem recriação e sem mensagens repetidas.
- Detalhes: [controles.md](controles.md#abertura-direta-em-d-input-no-aparelho-v055) e [protocolo.md](protocolo.md).

### Tema Claro do controle no app igual ao da página web

**Causa:** `TouchController.vue` usava `:global(html[data-theme="light-xbox360"]) .touch-pad[data-layout="dinput"]` num `<style scoped>`. O Vue troca o seletor inteiro pelo conteúdo do `:global()`, e a regra virava só `html[data-theme="light-xbox360"]`. No tema Claro, o azul do PlayStation valia para o app todo (até no XInput e no painel), e no D-Input os botões ✕ ○ □ △ ficavam com as cores do tema Escuro.

**Correção** (`TouchController.vue`, `ControllerView.vue`): seletores sem `:global`, que o Vue compila como `html[…] .touch-pad[data-v-…]`, com os mesmos valores do `controller.css`. A barra da tela de controle (P1-P4 e botões) recebe o mesmo azul no D-Input, como na página web. Explicação em [temas.md](temas.md#armadilha-global-em-style-scoped-v055).

**Mudança visível:** no tema Claro, o painel do app volta ao verde do tema (como até a v0.5.3); o azul fica só no controle em D-Input. No layout XInput do tema Claro, os botões voltam às cores do Xbox (A verde), como na página web.

### Regressão: com 4 jogadores de outros aparelhos, o último só assiste

**Sintoma:** com mais de 3 jogadores vindos de aparelhos diferentes (PC, notebook, tablet, celular), o 4º via a transmissão, mas nada do que ele apertava chegava ao jogo. Sempre o último a entrar.

**Causa:** o XInput do Windows tem só **4 posições** (`XUSER_MAX_COUNT`), para o sistema inteiro. A manete física de quem transmite (ou outro controle virtual, como o da Steam) ocupa uma delas. Os 4 slots do app (P1 a P4) criam 4 Xbox 360 virtuais pelo ViGEmBus, e o 4º fica **sem posição XInput**: o controle existe no Windows, recebe os comandos, mas nenhum jogo que lê XInput o enxerga. O hub não tinha como perceber; o único sinal era o selo "XInput N" faltando no card do jogador. A lógica de slots estava certa (o teste `four_viewers_of_different_origins_all_get_to_play` confirma: os 4 recebem slot e comandos).

**Correção** (`gamepad.rs`, `controllers.rs`):

- Antes de criar um Xbox 360 virtual, o hub confere se as 4 posições XInput já respondem como ocupadas (`XInputGetState` de 0 a 3, o que inclui manetes físicas e controles de outros programas). Se estavam cheias e o controle criado ficou sem posição, o slot recebe um **DualShock 4 virtual (D-Input)**, que não usa as posições do XInput. O Xbox 360 invisível é desconectado.
- A conferência é feita antes de criar, e não depois: depois, o próprio controle novo contaria como uma das 4, e num ViGEmBus antigo que não informa a posição um controle visível viraria DS4 por engano.
- Com o XInput cheio, a posição do controle novo é consultada até 5 vezes, com 20 ms entre elas (uma posição pode ter acabado de liberar). Sem o XInput cheio, não há espera.
- O card do jogador mostra o aviso (`padNote`) e o selo "D-Input (PS4)". Na próxima troca de slot, o hub tenta o XInput de novo. (Desde a abertura direta em D-Input, acima, o modo do aparelho também passa a ser D-Input e o aparelho é avisado.)
- Com até 4 controles XInput no PC, nada muda: os 4 slots continuam Xbox 360, como antes.

**Limite que continua:** jogos que só leem XInput aceitam no máximo 4 controles no PC, e isso é do Windows. Para 5 jogadores (4 de fora + a manete do PC), o jogo precisa aceitar controles de PlayStation (DirectInput, SDL, Steam Input). Num jogo só XInput, o 5º não tem como entrar; desconectar a manete física de quem transmite libera a posição.

### Testes

- `controllers::tests::fourth_player_becomes_ds4_when_xinput_is_full`: reprodução com 3 posições livres (PC com uma manete física). O 4º vira DS4, com aviso, e os comandos chegam a ele.
- `controllers::tests::four_players_stay_xinput_when_there_is_room`: com 4 posições livres, os 4 continuam Xbox 360, sem aviso.
- `controllers::tests::ds4_fallback_retries_xinput_after_a_slot_frees_up`: quando uma posição libera, mover o jogador tenta o XInput de novo.
- `controllers::tests::old_driver_without_index_never_demotes_a_visible_pad`: com um driver que não informa a posição, 4 jogadores em 4 posições continuam Xbox 360.
- `stream::sender::tests::four_viewers_of_different_origins_all_get_to_play`: 4 amigos (3 na sala, 1 só pela transmissão) recebem slot e comandos.
- O `MockBackend` ganhou `xinput_limit` e `hide_xinput_index` (opcionais) para simular o limite e um driver antigo. Sem eles, o comportamento simulado é o de antes.

## v0.5.4: lobby, D-Input no app, celulares de vários aparelhos na mesma transmissão e menos atraso na LAN

Versão `0.5.4` em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json`. O pacote de 16 bytes não mudou. O canal `input` ganhou as manetes 4 a 7 e o pedido `maxWidth`, e o convite ganhou o campo `z` (só no QR Code); versões anteriores ignoram os três. Use a mesma versão em todos os aparelhos para ter as correções dos dois lados. Detalhes em [remote-play.md](remote-play.md#o-que-mudou-na-v054) e [protocolo.md](protocolo.md).

### App (celular)

- **Lobby depois de conectar** (`DashboardView.vue`, `FriendRoom.vue`): a tela de controle não abre mais sozinha. O painel da sala mostra **📺 Jogar com a tela** (habilitado quando o PC transmite para o aparelho; se você tinha saído da transmissão, pede a conexão de novo) e **🎮 Usar só como controle**. A sessão de controle (manete nativa, tela bloqueada) continua ligada à conexão.
- **D-Input e modo claro no controle do app** (`padLayout.ts`, `usePadLayout.ts`, `TouchController.vue`, `ControllerView.vue`, `RemotePlayMenu.vue`, `native_pad.rs`): botão **🎮 XInput (Xbox)** / **🎮 D-Input (PS)** na tela de controle e no menu rápido do Remote Play, com L1/L2/R1/R2, △ ○ ✕ □ e as cores do layout PlayStation da página do controle. O modo vai no bit `FLAG_DINPUT` de cada pacote (toque, Gamepad API e, pelo comando novo `native_pad_layout`, a manete nativa). O tema (Escuro/Claro) já existia nas duas telas e segue valendo para os botões.
- **Botões menores e centro limpo** (`TouchController.vue`): cerca de 15% menores, mesma opacidade; Select, Home e Start foram para o topo.

### Regressão: celular pela web ligado a outro aparelho (vários controles)

**Sintoma:** com o notebook transmitindo para o PC e para o tablet, um celular sem app pareado pela página do controle do **tablet** não controlava o jogo. Numa versão antiga do PC, um celular pareado no PC que assistia funcionava.

**Causa:** os comandos de um celular pareado pela web vão para o hub do aparelho em que ele entrou (o tablet). Nada repassava esse hub para a transmissão. No PC funcionava por acaso: o ViGEmBus criava um controle virtual para o celular, o Windows o mostrava como manete, e a Gamepad API do player o mandava pelo canal `input` como se fosse uma manete local. No Android e no iOS não existe controle virtual, e no PC o caminho dependia do driver, do foco da janela e da ordem das manetes.

**Correção:** repasse explícito (`controllers.rs` `Hub::set_relay` e comando `controllers_relay`; `relay.ts`, `useRelay.ts`, `StreamPlayer.vue`, `RemotePlayView.vue`; `sender.rs`). Com o player aberto, os celulares pareados no aparelho saem pelo canal `input` como manetes 4 a 7, e o PC que transmite dá um slot a cada um (`Tablet#1234 📱1`). O controle virtual local deles é removido enquanto isso (no PC eles não aparecem em dobro). Minimizar, encerrar ou cair solta tudo do outro lado e devolve os controles locais.

### Web (PC)

- **"Assistir" virou "🎮 Jogar"** no aviso de transmissão recebida (`StreamPanel.vue`).
- **Sem barra de rolagem durante a transmissão** (`base.css`, `DashboardView.vue`): com o player aberto, a página por trás não rola e a barra lateral some.
- **QR Code de convite longo** (`invite.rs`, `peers.rs`, `InviteDialog.vue`): o QR Code sempre aparece. Usa o link completo; se não couber, a oferta comprimida (DEFLATE, campo `z`); se nem assim couber, o convite só para a rede local, com o aviso de enviar o link para a Internet. O link copiado não mudou. Dependência nova: `miniz_oxide` (Rust puro, já usada pelo Tauri).

### Latência e FPS na LAN

Teste relatado: atraso alto, tablet em ~10 FPS e notebook em ~30 FPS, com o PC transmissor em mais FPS. Causas e correções (tabela completa em [remote-play.md](remote-play.md#latência-e-fps-v054)):

| Causa | Correção |
| --- | --- |
| Taxa fixa de 20 Mbit/s por aparelho, sem reagir à perda do Wi-Fi | Taxa automática por aparelho, pela perda dos relatórios RTCP (`congestion.rs`) |
| Pedidos de quadro-chave em cascata e quadros-chave em rajada | No máximo um quadro-chave a cada 500 ms, VBV de 3 quadros, GOP de 4 s |
| Tablet decodificando até 2560 px | O Remote Play pede a largura da própria tela (`maxWidth`) |
| Quadro novo descartado na fila e o velho codificado | Caixa de 1 quadro que guarda o mais novo (`mailbox.rs`) |
| Conversão de cor numa thread só | Até 4 threads (`convert.rs`) |
| Imagem esperando o som (lip sync) | Vídeo e som em grupos de mídia separados |

### Testes

- Rust (`cargo test --lib`): 150 passaram, 1 ignorado. O ignorado (ponta a ponta, com captura real, Intel Quick Sync e dois receptores WebRTC) foi rodado à parte com `--ignored` e passou. Novos: repasse (só QR/código, nunca amigos; pacote sanitizado; soltar tudo ao sair ou mover; troca de modo sem controle local), manetes 4 a 7 e manete 8 recusada, `maxWidth` limitado, texto desconhecido ignorado, taxa automática, limite de quadros-chave, caixa de 1 quadro, conversão paralela igual à serial, grupos de mídia, VBV, QR Code de convite longo, oferta comprimida inválida e "bomba de compressão", D-Input na manete nativa.
- Node: 94 de 94 passaram. `tests/pad-layout.test.mjs` e `tests/relay.test.mjs` são novos; `remote-play` e `stream-metrics` foram ampliados (largura da tela, manete 0 a 7 no canal). Os testes de navegador da página do controle (`controller-ui`) falharam em 1 a 4 de 39 por tempo esgotado, em testes diferentes a cada rodada; a página e o teste não mudaram nesta versão.
- `vue-tsc --noEmit` sem erros.

### Não testado nesta versão

- Nada foi medido em aparelhos: o ganho de FPS e de atraso no tablet e no notebook, o repasse do celular pelo tablet e pelo PC, e o lobby no Android/iPhone.
- O efeito do VBV curto e do GOP de 4 s nos codificadores de cada fabricante (NVENC, Quick Sync, AMF). Um codificador que recuse o VBV ignora o valor, como antes.
- Sem build final (pedido desta etapa).

## v0.5.3: Remote Play no celular (jogos do PC direto no celular)

Versão `0.5.3` em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json`. Protocolo de 16 bytes, convite e mensagens da sessão não mudaram. Detalhes em [remote-play.md](remote-play.md).

- **Receptor no celular** (`useStreamReceiver.ts`): mesmo fluxo do player do PC, com o mesmo transmissor do Desktop (H.264 + Opus estéreo). Codecs preferidos na ordem HEVC → H.264 → resto, para a WebView usar o decodificador de hardware; buffer de recepção pelo perfil; som que começa mudo se a WebView bloquear e volta com um toque.
- **Tela do Remote Play** (`RemotePlayView.vue`): vídeo em tela cheia, paisagem, áreas seguras. Sem manete, controle virtual Xbox (o mesmo da v0.5.2) por cima do vídeo com opacidade ajustável. Com manete, só a imagem e o indicador de latência, FPS e rede.
- **Menu rápido** (`RemotePlayMenu.vue`): botão discreto na borda direita ou deslize da borda. Opacidade, perfil de bitrate/latência, som, tema e "Encerrar stream".
- **Motor compartilhado (Rust), compatível nos dois sentidos:**
  - `sender.rs`: o canal `input` aceita pedidos em texto (`{"type":"maxBitrate","bps":…}`), validados por `parse_control`. Antes o texto era ignorado, então PCs antigos continuam funcionando com celulares novos.
  - `stream/mod.rs`: limite de taxa por amigo (`set_viewer_cap`), taxa efetiva = a menor entre a da rota e os limites (`effective_bitrate`). Sem pedidos, a taxa é exatamente a de antes. O painel do PC mostra "pediu até N Mbit/s".
  - `native_pad.rs` / `lib.rs`: comando `native_pad_forward` e evento `native-pad-input`, para a manete nativa ir pelo canal da transmissão durante o Remote Play. No Desktop o comando não faz nada.
- **Plugin `pta-controller`:** comando novo `immersive` (Android: sem barras, sob o notch, tela ligada; iOS: tela ligada). `setLandscape` passou a contar pedidos, para a troca entre a tela de controle e o Remote Play não soltar a paisagem.
- **Desktop:** `StreamPlayer.vue` não mudou; o Remote Play só abre com `isMobile`. No `StreamPanel`, só o texto do aviso muda no celular ("🎮 Jogar no celular"), e no PC aparece o limite pedido por quem assiste.
- **Decisão: todo comando vai pelo canal da transmissão.** Toque, manete nativa e Gamepad API usam o canal `input` (sem retransmissão), que no PC tem prioridade sobre a sessão da sala para o mesmo slot. Assim o celular não muda de P1-P4 e não há duas fontes brigando.
- **Decisão: HEVC.** O receptor prefere H.265, mas o transmissor do PC continua em H.264 (Media Foundation), que todo celular decodifica por hardware. Um codificador H.265 no PC fica para uma etapa futura.
- **Segurança (revisão antes do commit):** pedido de taxa só de amigos autorizados, validado e limitado (só baixa, nunca sobe acima da rota). Comandos novos só mexem num booleano e na janela do próprio app. O Remote Play não aparece por cima da tela de bloqueio. Nenhum segredo no repositório; `.gitignore` revisado. Removidas três sobras de desenvolvimento da raiz: `sender.rs` (na verdade um `Cargo.toml` antigo da v0.4.0), `cleanup-temp.ps1` e `cleanup-done.txt`. Nenhum código fazia referência a elas.
- **Pendente:** compilar e testar em aparelhos (Android e iOS) e um teste de ponta a ponta PC → celular numa rede real.

## v0.5.2: controle adaptativo e execução com tela bloqueada (celular)

Versão `0.5.2` em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json`. Protocolo de 16 bytes, convite e mensagens não mudaram. Detalhes em [controle-adaptativo.md](controle-adaptativo.md).

- **Plugin próprio `pta-controller`** (`src-tauri/plugins/pta-controller`), só no celular: detecção de manetes (Android InputManager / iOS GameController), leitura nativa que vai direto ao Rust por JNI/FFI (`native_pad.rs`), Foreground Service com WakeLock parcial e notificação "Controle Ativo - Play Together Anywhere", Modo Economia OLED e trava de paisagem.
- **Tela de controle** (`ControllerView.vue`): controle virtual Xbox completo com multitoque e resposta tátil (plugin oficial `haptics`); com manete física, o controle some e aparece o cartão da manete (nome, conexão, bateria, slot).
- **Prioridade da manete física** em `friend.rs`: `send_native_input` liga a prioridade e `friend_input` (interface) é ignorado enquanto ela durar. A troca entre manete e toque acontece na mesma sessão, então o slot não muda. O Desktop nunca liga a prioridade.
- **Fallback:** sem a ponte nativa, a tela de controle usa a Gamepad API da WebView.
- **Decisão:** a sessão nativa (serviço, leitura da manete) acompanha a **conexão com a sala**, não a tela de controle aberta. Fechar a tela não derruba a manete nem o serviço.
- **Limite conhecido:** com o painel apagado, o Android não entrega eventos de manete a apps. A sessão continua e os comandos voltam ao acender a tela (o app aparece por cima do bloqueio). O Modo Tela Bloqueada / OLED é o caminho para jogar sem olhar a tela, nos dois sistemas.
- **Segurança (revisão antes do commit):** só a tela de controle aparece por cima da tela de bloqueio, e sair dela pede o desbloqueio do aparelho (comandos `lockscreen` e `unlock`). A notificação não mostra o Nick#ID na tela de bloqueio. Ferramentas de build atualizadas para fechar 5 alertas do `npm audit` (só de desenvolvimento): `vite` 6.4.6, `vue-tsc` 3, `typescript` 5.9. Com o TypeScript 5.9, `inputMessage` (streamMetrics.ts) passou a declarar `Uint8Array<ArrayBuffer>` (só o tipo).
- **Pendente:** compilar e testar o iOS (Mac com Xcode).

## v0.5.1-mobile-base: o mesmo app no Android e no iOS, com Deep Links e QR Code pela câmera

Versão `0.5.1` em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json`. Protocolo, convite (`pta1:`) e mensagens não mudaram: Desktop e celular conversam entre si e com a v0.4.4. Detalhes em [mobile.md](mobile.md).

- **Mesmo código nos dois.** Nenhuma tela foi duplicada. `usePlatform.ts` marca `<html data-platform>`, e `styles/mobile.css` só vale para `mobile`, então o layout do Desktop não muda.
- **Cofre:** `OsVault` usa o Keychain no iOS (o mesmo `keyring` do macOS) e o Android Keystore no Android (`android-native-keyring-store`). Mesmo registro e mesmas regras.
- **Deep Links:** esquema `pta1:` (o próprio texto do QR Code) e App Links / Universal Links em `https://<domínio>/join/…`. O convite recebido aparece no painel da sala e só conecta quando o usuário confirma.
- **QR Code pela câmera:** botão **📷 Ler QR Code do convite**, só no celular.
- **Plugins só no celular:** `tauri-plugin-deep-link` e `tauri-plugin-barcode-scanner` ficam em `cfg(any(target_os = "android", target_os = "ios"))` e não entram no build do Desktop.
- **Pendente:** compilar e testar em aparelhos Android e iOS (sem SDK/NDK nem macOS na máquina desta etapa); publicar os arquivos `.well-known` num domínio real.

## v0.4.4: fim da transmissão ao fechar a janela, tela preta ao minimizar e R2 segurado no P1

Os números de versão nos arquivos ficam a cargo do mantenedor (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`). Protocolo e mensagens não mudaram. **Atualize os dois PCs:** as três mudanças ficam no PC que **transmite**.

### 1. Fechar a janela transmitida encerra a transmissão para todos

**Sintoma:** com a fonte "janela", fechar o jogo no host deixava o outro PC vendo a tela do host.

**Causa:** a troca automática da 0.4.3. Com o jogo em tela cheia exclusiva, a captura de janela não recebe imagem, e a transmissão passava a usar a tela inteira. A partir daí, ninguém conferia mais a janela: fechar o jogo não encerrava nada, e quem assistia via a área de trabalho.

**Correção** (`stream/wgc_win.rs`, `stream/media.rs`): com a fonte "janela", a captura confere a janela a cada 100 ms (`window_state`), **inclusive depois da troca para a tela inteira**. Janela destruída (jogo ou app fechado) encerra a transmissão para todos, com "A janela transmitida foi fechada.". Quem assiste recebe o aviso de fim, e o player fecha.

**Tela inteira não muda:** com a fonte "Tela inteira", nada disso é conferido, e a transmissão continua mostrando o monitor como antes.

### 2. Janela minimizada: tela preta e sem som para quem assiste

**Antes:** a captura de janela simplesmente parava de mandar quadros, e quem assistia via a última imagem congelada, com o som do PC continuando.

**Agora** (`stream/media.rs`, `stream/convert.rs`):
- Com a janela **minimizada**, quem assiste vê **tela preta** (`black_nv12`, reenviada a cada 1 s para o player não achar que travou) e ouve **silêncio**. O áudio continua saindo como silêncio do Opus, quase sem banda, para voltar sincronizado.
- Quando a janela volta, a última imagem reaparece na hora, com quadro-chave, e o som volta.
- O host vê o aviso "A janela transmitida está minimizada ou atrás de outra: quem assiste vê tela preta e sem som até ela voltar.". O aviso some quando a janela volta.

**Decisão: "atrás de outra janela".** Na captura de janela normal, a janela em segundo plano continua aparecendo, porque o Windows entrega só ela, sem o que está por cima. Mas quando a janela foi **trocada pela tela inteira** (jogo em tela cheia exclusiva), estar em segundo plano também deixa a tela preta. Sem isso, quem assiste veria qualquer coisa que o host abrisse por cima do jogo (o próprio app, o navegador, a área de trabalho). Uma janela do mesmo programa em primeiro plano (menu ou diálogo do jogo) conta como o jogo.

### 3. R2 (e qualquer botão segurado) virando cliques repetidos no P1

**Sintoma:** segurar o R2 no P1, no PC que assiste, fazia o jogo do host receber vários cliques em vez de um aperto contínuo. Só no P1.

**Causa:** quem assiste e também está na sala do host tem **dois caminhos** para a mesma manete 1, e os dois chegam ao **mesmo slot** do host:
1. O canal "input" da transmissão (`StreamPlayer.vue`), que manda o estado real a cada 8 ms a 100 ms.
2. A sessão da sala (`friend.rs`), que **reenvia o último estado a cada 1 s** para não ser desconectada por silêncio. Com o player aberto, `useFriend.ts` para de atualizar esse estado, então o reenvio repete o estado de antes de o player abrir: "nada apertado".

Com o R2 segurado, a cada segundo chegava um "soltou" pela sessão e, logo depois, um "apertou" pela transmissão. O P2 ao P4 não tinham o problema porque só usam o canal da transmissão.

**Correção** (`controllers.rs`, `stream/sender.rs`): o host dá **prioridade ao canal da transmissão**. Enquanto chegam pacotes por ele (`apply_stream_input`), os pacotes da sessão da sala para o mesmo aparelho são ignorados. Com o player minimizado ou fechado, a transmissão para de mandar, e depois de 1,5 s (`STREAM_INPUT_PRIORITY`) a sessão volta a controlar a manete. Celulares não passam por esse caminho e não mudam.

### 4. Assinatura, versão no rodapé e números de versão

- **Rodapé** (`src/components/AppFooter.vue`, `src/App.vue`): "Play Together Anywhere v0.4.4 · © ano Juliano Ferreira Rodrigues · Licença MIT", embaixo de todas as telas. O player de transmissão, em tela cheia, fica por cima.
- **Versão sem cópia à mão** (`vite.config.ts`, `src/version.ts`, `src/env.d.ts`): o número vem do `package.json` no build (`__APP_VERSION__`), e o ano é o do build (`__BUILD_YEAR__`). Assim, o rodapé nunca mostra uma versão diferente da do build.
- **Licença MIT no rodapé, sem "todos os direitos reservados":** o projeto é declarado MIT, e as duas frases se contradizem.
- **Números de versão** trocados para 0.4.4 em `package.json`, `package-lock.json` (só os dois campos do projeto), `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` (só o pacote do app) e `src-tauri/tauri.conf.json`. O `scripts/package-release.ps1` lê a versão do `tauri.conf.json` e não precisou mudar.
- **README** atualizado: versão, autor, nomes dos arquivos da Release, novidades da 0.4.3 e da 0.4.4, limitações, problemas comuns, `logs\pta.log` e número de testes.

### Verificado

- `cargo test --lib`: 118 passaram, 0 falhas, 1 ignorado (o de ponta a ponta, que precisa de monitor). Testes novos:
  - `room_heartbeat_does_not_release_a_trigger_held_through_the_stream` reproduz o bug do R2: gatilho segurado pela transmissão mais o reenvio "nada apertado" da sessão.
  - `session_input_is_ignored_while_the_stream_drives_the_pad_and_returns_after`: a sessão é ignorada durante a transmissão e volta a valer depois do prazo.
  - `minimized_window_always_blanks_and_background_only_after_full_screen_swap`: regra da tela preta.
  - `black_frame_has_nv12_size_and_is_detected_as_black`: quadro preto com tamanho par e cor neutra.
  - Janela inexistente conta como fechada (`window_state`).
- `vue-tsc --noEmit` sem erros; 67 testes Node passaram.

### Não testado nesta versão

- Dois PCs reais: fechar e minimizar o jogo (em janela e em tela cheia exclusiva) durante a transmissão.
- O R2 segurado no jogo de corrida com a 8BitDo e a GameSir T3.
- Jogos que destroem e recriam a janela ao trocar de modo de vídeo. Para a transmissão, isso conta como "janela fechada" e ela acaba. Se acontecer, transmita a tela inteira ou deixe o jogo em janela.

## v0.4.3: correções do teste em LAN (tela preta, manete física, retomada e fechamento)

Versão de correção a partir dos testes da 0.4.2 (que não teve build próprio: os números de versão nos arquivos ainda diziam 0.4.1). Protocolo, convites e mensagens da transmissão **não mudaram**: a 0.4.3 conversa com a 0.4.1. Mesmo assim, atualize os dois PCs, porque as correções da manete ficam no PC que assiste e as da retomada ficam no PC que transmite.

### 1. Tela preta ao transmitir a janela de um jogo

**Sintoma:** o host mostrava "Ao vivo", o outro PC recebia só o som e a tela ficava preta. Com "Tela inteira" funcionava. O teste foi com Sonic & SEGA All-Stars Racing em tela cheia.

**Causa:** a captura de janela (Windows Graphics Capture) não recebe imagem de jogos em **tela cheia exclusiva**. Nesse modo, o jogo desenha direto no monitor e passa por fora da composição do Windows, que é de onde o Graphics Capture tira a imagem. A captura abre sem erro, mas não entrega nenhum quadro ou só entrega quadros pretos. O som vem por outro caminho (loopback do áudio do sistema), por isso continuava chegando.

**Correção** (`stream/media.rs`, `stream/convert.rs`):
- Se a janela não entrega **nenhum quadro em 3 s**, ou só quadros **pretos por 4 s**, a transmissão troca sozinha para a tela inteira e mostra o aviso "Esta janela não entrega imagem (comum em jogos em tela cheia exclusiva). Transmitindo a tela inteira no lugar."
- A detecção de quadro preto (`is_black_nv12`) olha cerca de 4 mil pontos da luminância, então quase não custa CPU.
- Janela **minimizada** não conta como defeito: a espera recomeça enquanto ela estiver minimizada.
- Depois da troca, fechar o jogo não encerra a transmissão, porque a fonte passou a ser a tela.

**Alternativa para quem quer só a janela:** pôr o jogo em modo janela ou "tela cheia sem borda" (borderless). Nesses modos o Graphics Capture funciona e nada além do jogo aparece.

### 2. Manete física no PC que assiste: drift e P1 oscilando

**Sintomas:** com a 8BitDo (modelo Black Myth: Wukong, USB) e, em menor grau, a GameSir T3 (USB), o analógico "andava sozinho" no jogo do host. O P1 alternava na tela entre "toque" e "física". O controle virtual do celular e o Ace Gamer Pocket ligado direto no host funcionaram bem. Isso mostrou que o problema estava no caminho **manete física → player → canal "input"**.

**Causas e correções:**

| Causa | Correção | Arquivo |
| --- | --- | --- |
| Zona morta **quadrada** de 0,1 por eixo e sem reescala. Analógico parado em 0,12 num eixo passava como movimento | Zona morta **radial** de 0,15 com reescala, igual à do celular. Fora dela, o valor começa do zero, sem salto | `friendPacket.ts` |
| Gatilho solto que descansa em 2% a 4% chegava ao jogo como meio apertado | Abaixo de 5% conta como solto | `friendPacket.ts` |
| O canal "input" é sem ordem. Um pacote velho (alavanca inclinada) que chegava depois do novo (alavanca solta) deixava a alavanca presa até o próximo reenvio | O host descarta pacotes que chegam atrasados, pelo número de sequência (u16, com volta no 65535) | `stream/sender.rs` |
| O pacote neutro de "soltar tudo" saía **sem a flag de manete física**. Cada vez que a manete sumia por um instante (cabo, janela sem foco), o host marcava o slot como "toque" e voltava para "física" no pacote seguinte | O pacote neutro de quem já usava manete física continua marcado como física. No host, um pacote neutro sem a flag também não rebaixa mais um aparelho físico para "toque" | `friendPacket.ts`, `StreamPlayer.vue`, `useFriend.ts`, `controllers.rs` |
| A posição P1 a P4 era a ordem da lista atual. Se uma manete sumia por um instante, a outra "subia" para P1 | Posições estáveis (`PadSlots`): cada manete mantém a posição enquanto estiver ligada, e se sumir por um instante volta ao mesmo lugar | `padSlots.ts`, `StreamPlayer.vue` |

### 3. Retomada da transmissão em LAN

**Sintoma:** às vezes dava para voltar à transmissão, às vezes era preciso parar e transmitir de novo. No teste, com a tela inteira, o PC que assistia perdeu a imagem e o botão de voltar não funcionou.

**Causas e correções:**

| Causa | Correção | Arquivo |
| --- | --- | --- |
| Com a tela inteira, 50 erros seguidos de captura (cerca de 5 s) **encerravam a transmissão para todos**. Isso acontece quando um jogo entra ou sai de tela cheia, troca a resolução, abre a tela do UAC ou bloqueia a tela. Depois disso, "Voltar" respondia "Esta transmissão já terminou." | A tela inteira tolera até cerca de 60 s de erros. Enquanto isso, o host mostra "A captura da tela foi interrompida… Tentando recuperar…", e o aviso some quando a imagem volta. Uma **janela** fechada continua encerrando na hora, como pedido | `stream/media.rs`, `stream/mod.rs` |
| Quando a **sessão** com o amigo caía e voltava, quem assistia saía da lista e a transmissão não era oferecida de novo | O host lembra quem estava assistindo. Quando o mesmo amigo (mesma chave) reconecta, a oferta é enviada sozinha e o player abre direto, sem "Assistir" | `stream/mod.rs` |
| Com a conexão de vídeo caída (`failed`), instável por muito tempo (`disconnected`) ou com a imagem congelada, o player ficava parado esperando um clique em "Reconectar" | O player reconecta sozinho: na hora em `failed`, depois de 6 s em `disconnected`, ou depois de 8 s sem quadro novo (o host reenvia a imagem parada a cada 1 s). São até 5 tentativas seguidas, e o contador zera quando a imagem volta. Só depois disso aparece o botão | `StreamPlayer.vue`, `useStream.ts` |

**O que ainda encerra a transmissão de propósito:** o host clicar em **Parar**, a **janela** transmitida ser fechada (com fonte "janela"), ou o host fechar o app.

### 4. App fechou sozinho

**Situação:** a falha não se repetiu e não havia nenhum registro. Na versão anterior, o build de release usava `panic = "abort"`: qualquer erro de programação em qualquer thread (codificador, captura, áudio) fechava o app na hora, sem mensagem e sem log. Essa é a explicação mais provável para o fechamento, mas não foi confirmada.

**Correções** (`crashlog.rs`, `lib.rs`, `stream/media.rs`, `Cargo.toml`):
- **Registro de falhas** em `%APPDATA%\org.playtogetheranywhere.app\logs\pta.log`. O arquivo guarda o início e o fim de cada execução, panics (mensagem, arquivo e linha, thread e pilha) e falhas nativas do Windows (código e endereço). Ao abrir, o app avisa no log se a execução anterior **não terminou normalmente**. O log passa de 512 KB para `pta.log.old`, e nada sai do PC.
- `panic = "unwind"` no release. As threads de **captura, codificador e áudio** rodam protegidas (`guarded`): um panic nelas encerra só a transmissão, com a mensagem "Erro interno em …", e o app continua aberto.

### Verificado

- `cargo test --lib`: 114 passaram, 0 falhas, 1 ignorado (o de ponta a ponta, que precisa de monitor).
- `vue-tsc --noEmit` sem erros.
- 67 testes Node (`friend-packet`, `friend-packet-043`, `gamepad-map`, `stream-metrics`) passaram. Testes novos: quadro preto, pacotes fora de ordem, pacote neutro que não rebaixa manete física, retomada depois da queda da sessão e data do log.
- Testes Node novos (`tests/friend-packet-043.test.mjs`): zona morta radial, reescala, gatilho em repouso, flag física no pacote neutro e posições estáveis.

### Não testado nesta versão

- Dois PCs reais com o jogo em tela cheia exclusiva (a troca automática para a tela inteira).
- As manetes 8BitDo e GameSir T3 no PC que assiste.
- Queda e volta da rede de verdade durante a transmissão.
- O registro de uma falha nativa real (só o caminho do panic tem teste indireto).

## v0.4.1: escolher a janela, vários amigos e voltar à transmissão

Convites, Nick#ID, celulares e o pacote de 16 bytes continuam iguais. **As mensagens da transmissão mudaram**: a v0.4.1 não transmite para a v0.4.0 nem assiste a ela.

### Entregue

- **Escolher a janela** (`stream/wgc_win.rs`, `StreamSetupDialog.vue`): lista das janelas abertas (título e executável, sem o próprio app, sem janelas escondidas ou de ferramenta). Captura com Windows Graphics Capture, sem cursor e sem a borda amarela do Windows 11. **Tela inteira** continua como opção. Fechar a janela encerra a transmissão com aviso.
- **Cópia GPU → CPU compartilhada** (`stream/capture_win.rs`): `Readback` e a interface `FrameSource`, usadas pela tela inteira e pela janela.
- **Vários amigos** (`stream/media.rs`, `stream/mod.rs`, `stream/sender.rs`): uma captura e uma codificação; as trilhas H.264 e Opus entram numa conexão WebRTC por amigo (até 8). Cada amigo tem os próprios slots de manete. Um amigo novo pede quadro-chave ao conectar.
- **Taxa ajustável** (`stream/encoder_win.rs`): se um amigo pela Internet entra numa transmissão da rede local, a taxa cai para 8 Mbit/s sem reiniciar o codificador.
- **Convidar durante a transmissão:** **Convidar** para quem está conectado e ainda não foi convidado, **Convidar de novo** para quem saiu.
- **Sair e voltar** (`auth.rs`): mensagens novas `streamLeave` (quem assiste saiu ou recusou; a transmissão continua para os outros) e `streamJoin` (pede uma oferta nova; só quem foi convidado recebe). `streamStop` passou a significar só "acabou para todos".
- **Esc minimiza** (`StreamPlayer.vue`, `DashboardView.vue`): o player fica escondido com a conexão aberta, as manetes mandam um pacote neutro e param, o som continua. **▶ Voltar à transmissão** (embaixo da tela e no painel) traz a imagem de volta. **Sair da transmissão** é um botão separado. **↻ Reconectar** quando a conexão cai.
- **Correção** (`stream/media.rs`): o aviso "Ao vivo" saía depois de o primeiro quadro já estar na rede. Agora sai antes. O teste de ponta a ponta pegou a diferença.
- Comandos novos: `stream_sources`, `stream_invite`, `stream_viewer_leave`, `stream_viewer_rejoin`, `stream_viewer_dismiss`. `stream_viewer_close` saiu.

### Decisões

| Decisão | Motivo |
| --- | --- |
| Windows Graphics Capture para uma janela, DXGI Desktop Duplication para a tela inteira | O Graphics Capture captura só a janela escolhida, mesmo coberta por outra, então nada além do jogo vaza. A duplicação continua como opção "Tela inteira" e para jogos em tela cheia exclusiva que não entregam imagem à captura de janela |
| Nada vem escolhido na lista de janelas | Quem transmite decide de propósito o que vai mostrar |
| O id da janela é conferido de novo no Rust | O valor vem do frontend: só uma janela visível da lista pode ser capturada |
| Uma codificação para todos os amigos | As trilhas `TrackLocalStaticSample` entram em todas as conexões; a CPU e a GPU não pesam mais com cada amigo. O custo é a mesma qualidade para todos (a da Internet, se um deles estiver fora da rede local) e o upload somado |
| Esc minimiza em vez de sair | Sair sem querer no meio do jogo derrubava a conexão. Minimizado, a conexão continua e a volta é imediata; sair de verdade é um botão separado, e mesmo assim dá para voltar com `streamJoin` |
| Minimizado, as manetes param | Quem minimizou provavelmente está usando outra coisa; o personagem fica parado em vez de receber comandos sem querer |
| Limite de 8 amigos | O upload cresce com cada amigo (8 × 8 Mbit/s pela Internet já são 64 Mbit/s) |

### Verificado

- `cargo test`: 109 testes passaram, 1 ignorado (o de ponta a ponta, que precisa de monitor).
- Teste de ponta a ponta rodado pelo mantenedor no Windows: vídeo (45 KB) e áudio (115 a 127 pacotes) chegaram aos dois receptores. A verificação do aviso "Ao vivo" falhou por causa da correção descrita acima; a rodada depois da correção ainda não foi registrada.
- `vue-tsc --noEmit` sem erros; 10 testes Node (`test:friend` e `test:stream`) passaram.

### Não testado nesta versão

- Dois ou mais PCs reais, pela rede local e pela Internet, com jogos de verdade.
- A tela do app em execução (lista de janelas, player, minimizar e voltar): compilada e checada por tipos.

## v0.4.0: transmissão de tela e som entre PCs, nos dois sentidos

Primeira versão da transmissão. Não chegou a ser publicada: a v0.4.1 a substitui.

### Entregue

- **Captura** (`stream/capture_win.rs`): tela inteira do monitor principal com DXGI Desktop Duplication, recriada sozinha quando o modo de vídeo muda.
- **Conversão** (`stream/convert.rs`): BGRA para NV12, BT.709 faixa limitada, com redução 2x acima de 2560 px (LAN) ou 1920 px (Internet).
- **H.264** (`stream/encoder_win.rs`): MFT de hardware (NVENC, Quick Sync, AMF) com eventos assíncronos; sem GPU, o MFT por software da Microsoft. Baseline, CBR, baixa latência, quadro-chave a cada 2 s e sob pedido (PLI/FIR).
- **Áudio** (`stream/audio_win.rs`, `pacer.rs`, `opus.rs`): WASAPI loopback, quadros de 10 ms, Opus 48 kHz estéreo com FEC e DTX.
- **WebRTC de quem transmite** (`stream/sender.rs`): webrtc-rs com trilhas H.264 e Opus e o canal `input` (sem ordem, sem retransmissão).
- **Sinalização e autorização** (`stream/mod.rs`, `auth.rs`): `streamOffer`, `streamAnswer`, `streamStop` pela sessão autenticada de `peers.rs` e `friend.rs`. Qualquer lado pode transmitir.
- **Player** (`StreamPlayer.vue`, `streamMetrics.ts`): tela cheia, métricas opcionais (FPS, latência, LAN/Internet), Opus estéreo pedido na resposta SDP, até 4 manetes locais enviadas ao PC que transmite.
- **Painel** (`StreamPanel.vue`, `useStream.ts`): **Transmitir minha tela** (um amigo por vez), andamento, **Parar** e o aviso **Assistir / Recusar**. Na v0.4.0, Esc fechava o player e encerrava a transmissão.

### Decisões

| Decisão | Motivo |
| --- | --- |
| DXGI Desktop Duplication para a tela inteira | Funciona do Windows 8 em diante, captura qualquer API gráfica (lê a imagem composta do monitor) e é o caminho usado por Sunshine e Parsec |
| Player no WebView2, não um decodificador em Rust | O Chromium do WebView2 já decodifica H.264 na GPU, tem buffer de recepção adaptativo e mostra o vídeo com baixa latência. Em Rust seria preciso um decodificador, um renderizador e um mixer de áudio |
| Conversão de cor na CPU | Menos código que o Video Processor do D3D11 e funciona com qualquer MFT (com e sem gerenciador D3D). Em 1080p custa alguns ms por quadro com `opt-level = 3` |
| `unsafe-libopus` em vez de `opus`/`audiopus` | É a libopus oficial traduzida para Rust: não precisa de cmake nem de compilador C para gerar o app |
| Sinalização pela sessão do convite | O par já foi autenticado e aprovado nessa conexão; não precisa de servidor nem de troca manual de código |
| Canal `input` não confiável | Um pacote de manete atrasado não pode segurar os seguintes. O estado inteiro vai em cada pacote e é reenviado a cada 100 ms |
| Taxa fixa (20 Mbit/s na LAN, 8 Mbit/s na Internet) | O webrtc-rs não ajusta a taxa do codificador pela banda disponível. Ficou para uma versão futura |

## v0.3.0: convite de amigos por Nick#ID e rota LAN / Internet

Celulares (QR Code e código de 6 dígitos), slots, retomada e o pacote de 16 bytes continuam iguais.

### Entregue

- **Convite de amigo** (`peers.rs`, `invite.rs`): link `pta1:` e QR Code, token de 128 bits, uso único, 10 minutos.
- **Identidade assinada** (`auth.rs`, `identity.rs`): o amigo assina com a chave Ed25519 do Nick#ID um desafio novo a cada conexão. O host também assina, e o cliente confere que a chave é a do convite.
- **Cartão Aceitar / Recusar** no PC do host (`JoinRequestCards.vue`), com Nick#ID, impressão digital e LAN/Internet. Aceito, o amigo ocupa um slot do mesmo hub dos celulares (`PairMethod::Friend`).
- **Amigos confiáveis** (`trust.rs`, `TrustedPeers.vue`): opcional ao aceitar. Entram sem cartão, com a assinatura conferida. Lista em `trust.json`. O cliente guarda as salas em que entrou e pode reconectar na LAN sem convite.
- **LAN Direta** (`discovery.rs`, `friend.rs`): UDP broadcast na porta 47810, conexão por WebSocket em `/peer`. Indicador verde.
- **Internet P2P** (`rtc.rs`): WebRTC com STUN público e TURN opcional (`network.json`). Indicador **Internet P2P**.
- **Cliente** (`FriendRoom.vue`, `useFriend.ts`): cola o link, acompanha o andamento e envia o estado de uma manete ligada ao PC dele (layout padrão da Gamepad API).
- Frontend: `ConnectionBadge` no painel Jogadores para amigos.

### Decisões

| Decisão | Motivo |
| --- | --- |
| O amigo usa o app, não o navegador do celular | A descoberta na LAN (UDP broadcast) e o WebRTC a partir de uma página `http://` na rede local não são possíveis num navegador. Navegadores também só liberam Ed25519 e chaves persistentes em contextos seguros |
| Descoberta por UDP broadcast, sem mDNS | Só precisa da biblioteca padrão e funciona em qualquer rede doméstica. O mDNS exigiria outra dependência e muitos roteadores o bloqueiam. O pedido do projeto aceita um ou outro |
| Sem servidor de sinalização: oferta no convite e resposta colada à mão | O projeto não depende de servidor central. O custo é um passo manual (copiar um código) na conexão pela Internet. Um servidor de sinalização opcional ficou para depois |
| Convite pela Internet só quando há candidato STUN ou TURN | Uma oferta só com endereços locais não adianta fora da rede e deixaria o link maior sem motivo |
| Um canal de dados confiável e ordenado | O diálogo de autorização precisa de entrega garantida. A entrada é reenviada a cada 1 s e a cada mudança, então um atraso não deixa o botão preso |
| Mesmo diálogo para WebSocket e WebRTC (`transport::Channel`) | Uma única implementação de autenticação e de sessão. O `serve_joined` do servidor atende celulares e amigos |
| Token do convite nunca trafega; vai um resumo com o nonce | Quem escuta a rede local não consegue reutilizar o convite |
| Chave pública só em hex minúsculo | Evita que a mesma chave apareça com duas grafias e fure a lista de confiáveis |
| Recusar não consome o convite | O dono pode ter recusado por engano ou o amigo pode tentar de novo. O convite expira de qualquer jeito |
| Confiança vale para Nick#ID **e** chave | O Nick#ID não é único. Mesmo nome com outra chave volta a mostrar o cartão |

### Limitações e pendências

- A conexão pela Internet exige uma troca manual de código de resposta. Não há reconexão rápida pela Internet para amigos confiáveis, só na LAN.
- Sem TURN, redes com NAT simétrico (algumas operadoras de celular e redes corporativas) podem não conectar.
- O cliente só repassa manetes com layout padrão da Gamepad API, sem calibração. Não há toque na tela no app de PC.
- A porta UDP 47810 precisa estar liberada no firewall do host para a LAN Direta. Se estiver ocupada (duas cópias do app), a descoberta fica desligada e o amigo cai para a Internet.
- Os testes de WebRTC rodam dois pares no mesmo PC, com candidatos locais. A conexão por STUN real, atravessando NATs, **não foi testada** nesta versão.
- O frontend (cartão, janela de convite, painel do amigo) foi verificado por tipos e compilação (`vue-tsc`, `vite build`), mas **não foi aberto numa janela real**: o ambiente de desenvolvimento não rodou o app Tauri.

## v0.2.1: melhorias no controle de celular

Pareamento, slots P1–P4, retomada e protocolo continuam compatíveis com a v0.2.0.

### Entregue

- **Modo D-Input no celular.** O botão **🎮 XInput (Xbox)** / **🎮 D-Input (PS)** no topo do controle alterna o tipo de controle virtual:
  - XInput: Xbox 360, como antes.
  - D-Input: DualShock 4 (HID/DirectInput).
  - No D-Input, os botões mudam para o padrão PlayStation: △ ○ ✕ □, L1/R1 e L2/R2. As posições não mudam. Select, Start e Home ficam iguais nos dois layouts (veja "Correções e ajustes", abaixo).
  - A escolha fica em `localStorage` (`pta.mode`).
- **Botão Home** (Guide no Xbox, PS no PlayStation; o rótulo na tela é "Home" nos dois) entre Select e Start. É repassado como um botão físico, então a Steam abre o overlay. A manete física ligada ao celular também envia o Home (botão 16 do mapeamento `standard` da Gamepad API).
- **Seletor de tema no celular** (**🌙 Escuro** / **☀️ Claro**). Usa os mesmos ids do PC (`dark-redmagic`, `light-xbox360`) e fica salvo em `localStorage` (`pta.theme`). O padrão é o Escuro, como no PC.
- **Paleta única para PC e celular:** o servidor entrega ao celular o próprio `src/styles/tokens.css` (rota `/tokens.css`).
- **Modo claro com fundo creme** (PC e celular). Veja [temas.md](temas.md).
- **Modo escuro do celular:** fundos cinza bem escuro do PC, e contornos de 2 px em vermelho (`--border-strong`) com o brilho do tema em todos os controles.
- **Painel Jogadores:** etiqueta com o modo de cada celular ("XInput (Xbox)" ou "D-Input (PS4)").
- **Mensagem `mode`** (PC → celular) com o resultado da troca. Se a troca falhar, o celular mostra o motivo.
- 21 testes novos no backend, 43 no total. Veja [testes.md](testes.md).

### Mudanças em relação à v0.2.0

| Item | v0.2.0 | v0.2.1 |
| --- | --- | --- |
| Controle virtual | Só Xbox 360 | Xbox 360 ou DualShock 4, por celular |
| Botão Home (`0x0400`) | Descartado | Repassado (Guide / PS) |
| Flags do pacote | Bit 0 (manete física) | Bit 0 e bit 1 (D-Input); outros bits zerados |
| Versão do protocolo | `0x01` | `0x01` (compatível) |
| Parâmetros do WebSocket | `cid`, `name`, credencial | Mais `mode` (`xinput` ou `dinput`) |
| Mensagens PC → celular | `welcome`, `slot`, `kicked`, `error` | Mais `mode` |
| Rotas HTTP | `/`, `/controller.js`, `/controller.css`, `/health`, `/ws` | Mais `/tokens.css` e `/gamepad-map.js` |
| Cores do celular | Cópia própria da paleta escura | O `tokens.css` do PC, nos dois temas |
| Fundo do modo claro | `#F3F5F4` / `#FFFFFF` | `#EFEADF` / `#FAF6EE` (creme) |
| Botão pressionado (celular) | `filter: brightness(1.8)` | Preenchido com `--accent` |
| Testes do backend | 22 | 45 |
| Testes da página do celular | Nenhum | 51 no Node e 39 num navegador headless (`npm run test:controller`) |
| Manete física | Índices W3C fixos | Perfis, normalização de eixos e chapéu, calibração por manete |
| Limite de pacotes | Nenhum | Celular: 1 a cada 16 ms. PC: 120 por segundo por conexão |
| Botão pressionado | Encolhia (`scale(0.94)`), o que causava o flicker | Só muda de cor |
| Dependência | `vigem-client` | `vigem-client` com o recurso `unstable_ds4` |

### Decisões

| Decisão | Motivo |
| --- | --- |
| D-Input = DualShock 4 virtual do ViGEmBus | É o controle DirectInput que a Steam, os jogos e o Windows reconhecem como PlayStation. O ViGEmBus já o oferece, então não foi preciso outro driver |
| Estado interno continua no layout do XInput; a conversão para DS4 fica em `gamepad::to_ds4` | O protocolo, o Hub e o celular não mudam por modo. A conversão é uma função pura, testável em qualquer sistema |
| Modo vai na URL e em cada pacote | Pela URL, o PC já cria o controle certo, sem um Xbox "fantasma" antes do DS4. O bit no pacote permite trocar sem reconectar |
| Versão do protocolo mantida em `0x01` | Os bits novos eram ignorados antes. Um pacote antigo continua com o mesmo significado. Isso foi verificado no teste `v020_packet_still_means_the_same` |
| Troca de modo limitada a 1 por segundo por celular | Cada troca pluga e remove um dispositivo no Windows. Sem limite, um celular poderia fazer isso sem parar |
| Pedido de troca dentro do intervalo fica pendente, sem ser descartado | O celular manda um pacote por segundo, então a troca acontece sozinha logo depois. O controle atual continua recebendo os botões, que têm o mesmo significado nos dois modos |
| Na troca de slots, cada celular leva o seu modo | O controle virtual continua pertencendo ao slot. Se o modo do novo ocupante for outro, o slot troca o tipo do controle |
| `tokens.css` do PC servido ao celular, sem cópia | Uma única fonte de cores. PC e celular não podem divergir |
| Cores de identidade dos botões (A/B/X/Y, △/○/✕/□) ficam no `controller.css` | São próprias do controle e não existem no PC. Há variantes mais escuras no tema claro, para manter o contraste sobre o creme |
| Contornos com `--border-strong` nos dois temas | No escuro fica vermelho (pedido); no claro, o verde de destaque, igual aos botões do PC |
| Fundo do QR Code continua branco | Os leitores de QR Code precisam de contraste máximo |

### Correções e ajustes (segunda parte da v0.2.1)

Feitos depois do primeiro teste com celulares. A versão continua 0.2.1.

#### Bugs corrigidos

| Bug | Causa | Correção |
| --- | --- | --- |
| A tela piscava ao apertar o RB e o L3 no tema Escuro, e o L3 no Claro (nos dois layouts) | O botão pressionado encolhia (`transform: scale(0.94)`). Com o dedo perto da borda, o ponto de toque saía do botão encolhido e o código soltava o botão. O botão voltava ao tamanho normal, o dedo caía dentro de novo, e o botão era apertado outra vez, várias vezes por segundo. Com o preenchimento vermelho e o brilho do Escuro, isso aparecia como um piscar. O L3 (o menor botão, com cantos arredondados que não contam como área de toque) e o RB (na borda da tela, onde o polegar encosta) eram os mais afetados. A reprodução no navegador mostrou de 3 a 9 "solta e aperta" por toque, em todos os botões | 1. O estado pressionado só muda cor; tamanho e posição nunca mudam. 2. Com o dedo fora de qualquer controle (vão, canto arredondado), o botão continua apertado até o dedo sair da tela ou entrar em outro botão. Arrastar de um botão para outro continua funcionando |
| A classe do botão era regravada a cada movimento do dedo | `classList.add/remove/toggle` regravam o atributo `class` mesmo sem mudança, o que forçava recálculo de estilo em cada movimento | `setDown()` só mexe no DOM quando o estado muda. Agora são 2 mudanças por toque (aperta e solta), antes eram cerca de 42 |
| O braço de baixo do D-Pad não respondia em parte da área | A dica "Tem uma manete?…" ficava por cima do D-Pad e recebia o toque. Foi encontrado nas capturas de tela desta revisão | A dica foi para o centro da tela, abaixo de Select/Home/Start, com `pointer-events: none` |

Proteções extras contra gestos do navegador sobre os controles: `touch-action: none`, `user-select: none`, `-webkit-touch-callout: none` e `-webkit-tap-highlight-color: transparent` em toda a área de toque.

#### Ajustes visuais

| Ajuste | Antes | Depois |
| --- | --- | --- |
| Verde no layout PlayStation | Tema Claro: contornos, destaques, P1, Home e analógicos em verde Xbox (`#107C10`); △ verde nos dois temas | Azul: `--accent` e `--border-strong` `#0B5CC4`, `--accent-bright` e `--focus-ring` `#2B7DE9`; △ `#38BDF8` (Escuro) e `#0369A1` (Claro). O layout Xbox não mudou |
| Select / Start | Share / Options no layout PlayStation | "⧉ Select" e "☰ Start" nos dois layouts |
| Botão central | "Xbox" / "PS" | "Home" nos dois layouts |
| Símbolos △ ○ □ ✕ | Caracteres de fonte: cada um com tamanho e linha de base diferentes, desalinhados | SVG na mesma caixa, centrados no botão, com o mesmo traço. O ✕ (12 de 24 unidades) é a referência: ○ 12,6, □ 11,2 e △ 14 × 12, para terem o mesmo peso visual |

#### Decisões

| Decisão | Motivo |
| --- | --- |
| △ também ficou azul (mais claro que o ✕) | O pedido era trocar todo verde do layout PlayStation por azul. Se preferir o △ verde original, basta mudar `--face-y` no `controller.css` |
| O azul só vale no layout PlayStation | No layout Xbox, o verde do tema Claro é a cor do PC e continua igual |
| Textos de cada layout no HTML (`.for-xbox` / `.for-ps`), alternados pelo CSS | Saiu a tabela `LABELS` do JavaScript. Trocar o layout é só mudar `data-layout`, e nenhum texto é montado em JS |
| Teste de interface com Chrome/Edge headless, sem dependências novas | Reproduz o flicker com toques reais e falha se ele voltar. Ele falhou com o código antigo e passa com a correção. Usa o navegador já instalado e o `node:test` |

### Estado de verificação

| Verificação | Resultado |
| --- | --- |
| `cargo test` | 43 passam, 0 falham |
| `cargo build` | Sem warnings |
| `npm run test:controller` (página do celular no navegador) | 25 passam, 0 falham |
| `vue-tsc --noEmit` e `vite build` | Sem erros |
| `node --check src-tauri/controller/controller.js` | Sem erros de sintaxe |
| Capturas de tela nos 4 temas e layouts | Conferidas: ícones PS centralizados, sem verde no PlayStation, botão pressionado sem mudar de tamanho, dica fora do D-Pad |

Ainda falta teste manual em celular real e no ViGEmBus real: flicker no aparelho, DS4 visto pelo Windows e pela Steam, Home abrindo o overlay da Steam.

### Mapeamento de manetes físicas Bluetooth (terceira parte da v0.2.1)

Problema: com uma manete Bluetooth ligada ao celular (por exemplo, a Ace Pocket), os botões físicos não batiam com os da tela. Pelo toque funcionava.

#### Causas

| Causa | Detalhe |
| --- | --- |
| Índices W3C fixos | `readGamepad` lia sempre os índices do layout `standard`, mesmo com `mapping !== "standard"`, e só mostrava um aviso |
| `mapping` não confiável no Android | O Chrome do Android reporta `"standard"` mesmo quando os índices estão errados ([issue 40110064](https://issues.chromium.org/issues/40110064)). Confiar só no `mapping` não resolve |
| Layout Switch | Manetes com botões no estilo do Switch (A à direita, B embaixo), como a AceGamer Pocket no modo N-S, mandam pelo nome do botão. A tela segue a posição. Resultado: A↔B e X↔Y trocados |
| Eixos ignorados | Gatilhos e D-Pad que chegam como eixos (comum em HID e DirectInput) não eram lidos |
| Sem zona morta no analógico físico | O ruído de um analógico parado mudava o estado a cada quadro e gerava até um pacote por quadro |

#### Entregue

- **`gamepad-map.js`**: módulo puro com perfis, leitor com histerese e zonas mortas, decodificação de chapéu, calibração e sanitização. Veja [controles.md](controles.md#manete-física-normalização-v021).
- **Camada única**: toque e manete produzem o mesmo estado lógico (os nomes de botão da tela), e `commit()` é o único conversor para o pacote, em XInput e em D-Input.
- **Perfis embutidos**: Padrão (W3C), Layout Switch (Ace Pocket / AceGamer, detectado pelo nome), HID genérico (Android/Linux) e DirectInput genérico.
- **Painel "Manete conectada"**: mostra o nome e o mapeamento, tem a lista de perfis, a linha "Apertado agora" (conferência ao vivo), **Calibrar / Remapear** e **Esquecer esta manete**.
- **Calibração**: 21 passos; aceita botão, eixo ou chapéu; exige soltar entre passos; recusa repetidos; Pular e Cancelar; nada vai ao jogo enquanto calibra; salvo por `gamepad.id`.
- **Limites de envio**: o celular envia no máximo 1 pacote a cada 16 ms. O PC aplica no máximo 120 por segundo por conexão e nunca perde o último estado.

#### Decisões

| Decisão | Motivo |
| --- | --- |
| A posição física manda (padrão W3C), não o nome impresso no botão | A tela é posicional: o botão de baixo é A/✕. Assim a mão faz o mesmo movimento na tela e na manete. Quem prefere pelo nome pode calibrar |
| Perfil pode valer mesmo com `mapping === "standard"` | O Chrome do Android diz "standard" para tudo |
| Ace Pocket detectada pelo nome, com troca a um toque na lista | O nome Bluetooth e os índices reais não foram confirmados. Se a manete estiver no modo X-Input com o mesmo nome, basta escolher "Padrão" |
| Calibração salva por `gamepad.id` no celular | Cada manete tem o seu mapeamento, e o mesmo modelo costuma ter o mesmo id |
| Módulo separado (`gamepad-map.js`) e puro | Testável no Node sem navegador; o `controller.js` cuida só da tela e da rede |
| Eixo de gatilho só conta depois de visto em repouso | Evita gatilho fantasma pela metade (o Chrome reporta 0 antes do primeiro movimento) |
| Limitador no PC guarda o pacote mais recente em vez de descartar | Descartar poderia perder um "soltou o botão" e deixar o botão preso no jogo |
| Só números finitos contam (texto, NaN e Infinity viram 0) | Os valores vêm do driver da manete e do navegador; nada é convertido implicitamente |

#### Estado de verificação

| Verificação | Resultado |
| --- | --- |
| `cargo test` | 45 passam (2 novos: limitador e flooding por WebSocket) |
| `cargo build` | Sem warnings |
| `tests/gamepad-map.test.mjs` | 23 passam |
| `tests/controller-ui.test.mjs` | 34 passam (9 novos) |
| `vue-tsc --noEmit` | Sem erros |
| `node --check` em `controller.js` e `gamepad-map.js` | Sem erros |

Falta testar com a Ace Pocket real (roteiro em [testes.md](testes.md#verificação-manual), passo 10). O resultado deve confirmar ou ajustar o padrão de nome e os índices do perfil "Layout Switch".

### Gatilhos traseiros L2/R2 (ZL/ZR) na calibração (quarta parte da v0.2.1)

Problema: na calibração, os gatilhos traseiros de manetes como a Ace Pocket não eram reconhecidos ao apertar, ou disparavam sozinhos.

#### Causas

| Causa | Efeito |
| --- | --- |
| O repouso de cada eixo era uma foto fixa do início da calibração, e o Chrome reporta **0** num eixo de gatilho até o primeiro movimento | Ao soltar, o gatilho ia para o repouso real (-1), que parecia "fora do repouso". O passo não terminava (esperava soltar para sempre) ou o passo seguinte capturava esse -1 como aperto fantasma |
| O repouso salvo era calculado no valor cru (`rest = base < -0.5 ? -1 : 0`) | Gatilho que repousa em +1 e vai a -1 era salvo com repouso 0 e lia só metade do curso |
| Botão só contava a partir de 0,6 e o flag `pressed` era ignorado | Gatilho em `buttons[]` com curso curto, ou que só liga `pressed`, não era capturado |
| Passos pulados ficavam sem vínculo | Não dava para recalibrar só L2/R2 sem refazer tudo |

#### Entregue

- **`createCapture`** (substitui `detectInput` e `isAtRest`): uma máquina de estados (esperando soltar → ouvindo → segurando) que monitora ao mesmo tempo:
  - `buttons[]`: `pressed` ou `value > 0,35`;
  - `axes[]`: deslocamento de 0,5 ou mais em relação ao repouso atual do eixo;
  - chapéus.
- **Zero dinâmico**: o repouso de cada eixo começa na foto inicial. Ele é atualizado na soltura de cada controle capturado e quando um eixo fica parado fora do repouso por ~250 ms. O vínculo de eixo é calculado na **soltura**: `dir` pelo sinal de (pico − soltura) e `rest` no sentido do aperto. Isso acerta repouso -1, +1 e 0.
- **"Calibrar só L2/R2 (ZL/ZR)"**: atalho com só os 2 passos dos gatilhos.
- **"Agora solte."**: aviso enquanto o controle está apertado, já que a captura só acontece ao soltar.
- **`mergeProfile`**: o que foi calibrado substitui, o que foi pulado fica como no perfil em uso. Entradas e eixos em conflito saem do perfil antigo (sem disparo duplo nem fantasma), e pares legítimos ficam.
- **Leitura**: um botão com `pressed: true` conta como apertado mesmo com valor baixo.
- **`tests/support/browser.mjs`**: o Chrome agora é encerrado se a abertura falhar depois de ele iniciar (antes, o `node --test` ficava preso). Também há nova tentativa enquanto a aba inicial ainda não aparece na lista do DevTools.

Detalhes em [controles.md](controles.md#gatilhos-traseiros-l2r2--zlzr--ltrt-em-eixos-zero-dinâmico).

#### Decisões

| Decisão | Motivo |
| --- | --- |
| Capturar só na soltura | É o único momento em que se sabe o repouso real de um gatilho em eixo e, com ele, o sentido do aperto |
| Repouso salvo "no sentido do aperto" (`dir × soltura`) | Um único formato (`{ a, dir, rest: -1 }`) cobre gatilhos de -1 a 1 e de 1 a -1, sem caso especial na leitura |
| Botão tem preferência sobre eixo quando os dois acendem juntos | Alguns controles mandam o gatilho nos dois. O botão não depende de repouso |
| Limiar de captura de 0,35 para botões e de 0,5 para eixos | 0,35 pega gatilhos com curso curto, como pedido. 0,5 em eixo fica bem acima da zona morta dos analógicos (0,12), então um analógico encostado não vira gatilho |
| Adotar como repouso um eixo parado por ~250 ms enquanto espera soltar | Cobre o gatilho que "acorda" de 0 para -1. A instrução "solte tudo" evita adotar um analógico segurado |
| Juntar com o perfil em uso em vez de começar do zero | Recalibrar só L2/R2 não pode estragar o resto. Isso preserva os perfis automáticos |

#### Estado de verificação

| Verificação | Resultado |
| --- | --- |
| `tests/gamepad-map.test.mjs` | 41 passam (18 novos) |
| `tests/controller-ui.test.mjs` | 36 passam (2 novos) |
| `cargo test` | 45 passam |
| `node --check` em `controller.js` e `gamepad-map.js` | Sem erros |

### Select, Start e gatilhos sem reação, e diagnóstico ao vivo (quinta parte da v0.2.1)

Problema: com a AceGamer conectada por Bluetooth, apertar Select, Start ou os gatilhos traseiros não fazia nada, nem na tela de configuração.

#### Causas encontradas no código

| Causa | Efeito |
| --- | --- |
| A captura só começava a ouvir depois de ver **todos** os botões e eixos em repouso, e um eixo só era aceito como novo repouso se ficasse parado | Um eixo de sensor (giroscópio ou acelerômetro: a AceGamer tem giroscópio de 6 eixos, e o Chrome do Android expõe eixos extras) **nunca para**. A calibração ficava esperando "tudo solto" para sempre e não reconhecia nada, nem Select, Start ou gatilhos. Reproduzido no teste `REPRODUÇÃO: eixos de sensor …` |
| Botão ativo em repouso bloqueava do mesmo jeito | Mesmo efeito |
| Limiares altos (0,35 em botão, 0,5 em eixo) e `touched` ignorado | Gatilhos de curso curto e botões que só ligam `touched` passavam despercebidos |
| A captura ficava com o primeiro controle que se mexia | Um analógico encostado sem querer podia "ganhar" do botão de verdade |
| Só uma manete era observada, e eixos acima do índice 15 eram cortados | Um botão vindo por um segundo dispositivo, ou um gatilho depois dos eixos de sensor, ficava invisível |

O código não tem como contornar um botão que **o sistema ou o navegador não entrega** à página. Por isso o diagnóstico ao vivo mostra o que chega de fato.

#### Entregue

- **Medição do repouso** (`createBaseline`, cerca de 0,5 s) no início da calibração. Detecta os eixos-sensor (que ficam de fora) e os botões presos (ignorados até serem soltos).
- **Captura ampla** (`createCapture` reescrito):
  - lê todos os botões (`pressed`, `touched` ou valor > 0,15) e todos os eixos (variação > 0,15), até os índices 31;
  - escolhe ao soltar: o botão de maior valor, senão o eixo que mais se moveu (se passou de 0,4; 0,5 em analógico);
  - movimento pequeno é recusado com aviso;
  - um eixo inquieto passa a ser tratado como sensor depois de cerca de 2 s (ou 5 s segurando), para a captura nunca ficar presa.
- **Diagnóstico ao vivo** (`describeActivity`) no painel da manete e na calibração. Mostra `bN`, `bN=valor`, `bN(toque)`, `aN=±v` e os sensores ignorados, para todas as manetes conectadas ("Outra manete [N] …"), atualizado a cada 100 ms.
- **Eixos até o índice 31** (antes 15).
- **Testes**: o `connectPad` dos testes de navegador agora espera o painel da manete aparecer, em vez de esperar um tempo fixo. Isso eliminou uma falha intermitente.

#### Decisões

| Decisão | Motivo |
| --- | --- |
| Detectar a partir de 0,15, mas exigir 0,4 para aceitar um eixo | Nada passa despercebido, e um toque leve no analógico não vira "Select" |
| Escolher no fim do aperto (o que mais se moveu) em vez do primeiro que se mexeu | Mais robusto quando o gatilho mexe um pouco o analógico ou vem em botão e eixo ao mesmo tempo |
| Sensores pela amplitude em repouso (> 0,1) e, depois, pela inquietação (mudou em mais da metade das leituras) | Pega giroscópio e acelerômetro sem confundir com a oscilação normal de um analógico parado (< 0,05). Na fase "escutando" isso não se aplica, para um polegar apoiado no analógico não o desativar |
| Diagnóstico de todas as manetes, mas leitura só da primeira | Mostra se Select e Start chegam por outro dispositivo. Ler duas manetes ao mesmo tempo só vale a pena com dados reais que mostrem esse caso |
| Diagnóstico atualizado a cada 100 ms e só quando o texto muda | Não pesa no laço de leitura e não gera tráfego (é só tela) |

#### Estado de verificação

| Verificação | Resultado |
| --- | --- |
| `tests/gamepad-map.test.mjs` | 51 passam (10 novos) |
| `tests/controller-ui.test.mjs` | 39 passam (3 novos) |
| `cargo test` | 45 passam |
| `node --check` em `controller.js` e `gamepad-map.js` | Sem erros |

Falta o teste com a AceGamer real (roteiro em [testes.md](testes.md#verificação-manual), passo 13). O diagnóstico vai mostrar o que ela envia para Select, Start, ZL e ZR.

## v0.2.0: Etapa 2 (celular como controle)

### Entregue

- Servidor na rede local (`0.0.0.0`, portas 47800 a 47809) que serve a página de controle e aceita WebSocket.
- Pareamento por QR Code e por código de 6 dígitos, com validade de 10 minutos.
- Até 4 jogadores (P1 a P4), com prioridade de slots para quem entra por QR Code, troca de slots e desconexão pelo PC.
- Retomada de conexão: o celular volta ao mesmo slot se o Wi-Fi cair.
- Página de controle no celular: A, B, X, Y, LB, RB, LT, RT, Start, Select, D-Pad com diagonais, dois analógicos, L3 e R3, vários dedos, vibração, tela cheia.
- Suporte a manete física ligada ao celular (Gamepad API).
- Controle Xbox 360 virtual por slot, via ViGEmBus no Windows. Nos outros sistemas, um backend simulado para desenvolvimento.
- Protocolo binário de 16 bytes. Veja [protocolo.md](protocolo.md).
- Frontend: botão "Conectar Controle Celular", janela do QR Code e painel de jogadores com arrastar e soltar.
- 17 testes novos no backend. Veja [testes.md](testes.md).

Detalhes em [controles.md](controles.md).

### Mudanças em relação à v0.1.0

| Item | v0.1.0 | v0.2.0 |
| --- | --- | --- |
| Servidor local | Só `127.0.0.1`, responde "ok" | `0.0.0.0` na faixa 47800 a 47809, HTTP e WebSocket |
| Comandos Tauri | 3 | 8 |
| Testes do backend | 5 de identidade e 1 de servidor | 22 no total |
| Dependências Rust | Identidade | Mais `axum`, `tokio`, `futures-util`, `qrcode`, `local-ip-address`, `vigem-client` (só Windows), e `tokio-tungstenite` nos testes |
| Janela | Padrão | `dragDropEnabled: false`, para o arrastar entre slots funcionar |

### Decisões

| Decisão | Motivo |
| --- | --- |
| Página do controle em JavaScript puro, embutida no executável | Sem etapa de build, sem dependência externa, e a mudança vai junto com o app |
| Controle virtual pertence ao slot, não ao celular | Trocar a ordem dos jogadores não recria dispositivos nem muda o número XInput |
| Pacote binário de 16 bytes com bits do XInput | Repasse direto ao controle virtual, sem conversão de botões |
| QR Code com prioridade sobre o código | Quem está do lado do PC (QR) fica com os primeiros slots. Quem entrou por código fica nos últimos e pode ser substituído |
| Chaves de retomada só em memória | Fechar o app encerra a sessão. Não há segredo extra no disco |
| ViGEmBus no Windows, backend simulado nos demais | Controle virtual real só existe com o driver. O simulado mantém o fluxo testável em qualquer sistema |
| HTTP sem criptografia | Rede doméstica, sem certificado confiável para IP local. Limitação documentada |

### Estado de verificação (revisão da documentação)

- `cargo test`: 22 passam, 0 falham.
- `vue-tsc --noEmit`: sem erros.
- O mantenedor testou o app com celulares reais até o ponto atual. Os resultados não estão registrados em arquivo.
- Não há testes automatizados do frontend nem do `controller.js`.

### Ajustes da revisão

- Removida a chave `dragDropEnabled` duplicada em `src-tauri/tauri.conf.json`. O arquivo continua JSON válido.
- Apagado `src-tauri/out_probe.txt`, que era sobra de teste.
- `.gitignore` reescrito com proteção para dados sensíveis (`.env*`, chaves e certificados, credenciais, `.kiro/settings/`, identidade exportada), além de builds, logs, temporários e arquivos de editor e sistema. O `Cargo.lock` não é ignorado, por ser um aplicativo.
- Regra do projeto: todo arquivo novo que possa conter dado sensível entra no `.gitignore` na mesma alteração.

## v0.1.0: Etapa 1 (fundação)

### Entregue

1. Estrutura inicial com `src/` (Vue 3, Composition API, TypeScript) e `src-tauri/` (Rust, Tauri v2).
2. Sistema de design tokens CSS com dois temas alternáveis na hora. Veja [temas.md](temas.md).
3. Módulo Rust de identidade local com Nick, sufixo de 4 dígitos e par de chaves Ed25519 no cofre do SO. Veja [identidade.md](identidade.md).
4. Tela principal com `Nick#ID`, botão de tema e status do servidor local, e tela de onboarding para a primeira execução.
5. `README.md` na raiz com a versão, o propósito, a arquitetura e as instruções de execução.

### Ajustes posteriores

- Os nomes exibidos dos temas passaram de "RedMagic" e "Xbox 360" para **Escuro** e **Claro**. Os identificadores internos (`dark-redmagic`, `light-xbox360`) foram mantidos para não perder a preferência salva de quem já usa o app.
- Criada a pasta `doc/`.

### Decisões

| Decisão | Motivo |
| --- | --- |
| Registro único no cofre do SO, sem criptografia própria | O cofre já protege por usuário do SO. Menos código sensível |
| Chave privada só no Rust | O frontend não precisa dela e a webview é a superfície mais exposta |
| Recusar criar identidade se o registro estiver corrompido | Evita destruir uma identidade que ainda poderia ser recuperada |
| Crate `keyring` v3 com os três backends | Um só código para Windows, macOS e Linux |
| Ícones provisórios gerados por script | Necessários para compilar no Windows. Devem ser trocados |

## Pendências

- Arquivo `LICENSE` (MIT está declarado nos manifestos).
- Ícones definitivos (`npx tauri icon <imagem>`).
- Testes do frontend Vue (o `controller.js` passou a ter testes no navegador na v0.2.1).
- Rodar `npm run test:controller` em CI (precisa de Chrome/Edge/Chromium no ambiente).
- Backup e exportação da identidade.
- Criptografia do tráfego na rede local (hoje HTTP simples).
- Limite de tentativas de código por IP.
- Registrar os resultados da verificação manual com celulares.
- Verificar no Linux a dependência do Secret Service (libdbus).
- Os controles de celular ainda não usam a identidade (`Nick#ID`) para nomear o jogador. O nome vem do celular.
- Testar o modo D-Input e o botão Home com o ViGEmBus real e registrar o resultado em [testes.md](testes.md#verificação-manual).
- Vibração e LED vindos do jogo (o ViGEmBus avisa por notificação; hoje o PC não repassa ao celular).
