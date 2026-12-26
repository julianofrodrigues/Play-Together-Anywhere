# Som da transmissão (v0.6.0)

Até a v0.5.8 o PC mandava todo o som que saía nas caixas ou no fone (WASAPI loopback). Quem conversava pelo Discord enquanto transmitia mandava junto a voz dos amigos, e eles se ouviam com atraso. Agora quem transmite escolhe de onde vem o som, na etapa **3. Som** da tela **📺 Transmitir**.

## Escolhas no PC

| Escolha | O que vai para quem assiste | Padrão |
| --- | --- | --- |
| 🎯 **Só o som desta janela** | Só o som do app dono da janela transmitida e dos processos filhos dele. Discord, música e notificações ficam só com você | Ao transmitir uma janela |
| 🎮 **Som de outro app** | Só o som de um app escolhido na lista (os apps com janela aberta) | |
| 🔇 **Som do PC sem alguns apps** | Tudo, menos o primeiro app da lista que estiver aberto. A lista é editável (padrão: `Discord.exe`) | Na tela inteira |
| 🔊 **Som do PC inteiro** | Tudo, como antes. Inclui a voz do Discord | |

- A última escolha e a lista ficam salvas no aparelho (`localStorage`, chave `pta.audio`).
- Durante a transmissão, o painel mostra a linha **🔊** com a escolha e o estado: por exemplo, "Som do PC sem Discord.exe: quem assiste não ouve esse app" ou "Som do PC inteiro (Discord.exe não está aberto)".
- **Distinguir som "do PC" de som "recebido pela rede" não existe no Windows.** Para o sistema, o Discord é só mais um app tocando som. Por isso a solução é escolher o app (incluir ou excluir).

### Quando "só o som da janela" fica mudo

O som nem sempre sai do mesmo processo da janela:

- **Navegadores (Chrome, Edge):** o som sai de um processo filho do navegador. A captura pega a árvore inteira, então funciona.
- **Apps com vários processos de mesmo nome** (Discord, Spotify): o app procura o processo mais alto com o mesmo nome (`root_of` em `audio_target.rs`).
- **Launchers e apps da Microsoft Store:** a janela pode ser de um processo (`ApplicationFrameHost.exe`, o launcher) e o som de outro. Use **🎮 Som de outro app** e escolha o processo do jogo.

## Como funciona

| Peça | Arquivo | Função |
| --- | --- | --- |
| Escolha e validação | `src-tauri/src/stream/audio_target.rs` | `AudioChoice` (o que a interface pede), validação dos nomes (`valid_exe`), processo mais alto de um app (`root_of`, `find_app`), primeiro app aberto da lista (`pick_excluded`) |
| Plano | `stream/mod.rs`, `audio_plan` | Resolve a escolha em `AudioPlan` antes de a transmissão começar. Um app que não está aberto recusa a transmissão na hora, em vez de começar muda |
| Captura | `stream/audio_win.rs` | Loopback do dispositivo padrão (PC inteiro) ou *process loopback* (`ActivateAudioInterfaceAsync` com `VAD\Process_Loopback`, incluindo ou excluindo a árvore de um PID), com evento de "há som" |
| Lista de processos | `audio_win.rs`, `processes` | Foto do sistema (ToolHelp32): PID, PID do pai e nome do executável |
| Interface | `src/composables/audioChoice.ts`, `StreamSetupDialog.vue`, `StreamPanel.vue` | As mesmas regras dos nomes (o Rust confere de novo), as preferências salvas, a etapa **3. Som** e a linha **🔊** do painel |

- **Exclusão de vários apps:** o Windows exclui uma árvore de processos por captura. O PC exclui o **primeiro app da lista que estiver aberto** e confere a lista de novo a cada 2 s: se o Discord abrir depois de a transmissão começar, ele passa a ser excluído sozinho, e se ele reiniciar com outro PID, a captura acompanha.
- **Sem som em vez de vazar:** se o Windows não permitir o *process loopback* (Windows 10 anterior à versão 2004, build 19041), a transmissão segue **sem som** e o painel explica. Voltar sozinho ao som do PC inteiro mandaria justamente o que a pessoa quis esconder.
- **Mudar de fone ou de saída:** o *process loopback* segue o dispositivo padrão sozinho. O loopback do PC inteiro reabre a captura, como antes.
- O resto da cadeia não mudou: quadros de 10 ms (`pacer.rs`), Opus e WebRTC. A janela minimizada continua mandando silêncio.

## Requisitos

- **Só o som de um app** e **PC sem alguns apps:** Windows 10 versão 2004 (build 19041) ou mais novo, ou Windows 11. A documentação da Microsoft cita a build 20348, mas a API funciona a partir da 19041 (a mesma que o OBS usa na "Captura de áudio de aplicativo"). O Windows 10 22H2 (build 19045) atende.
- **Som do PC inteiro:** qualquer Windows 10 ou 11, como antes.

## No celular (Android)

- Na etapa **3. Som**, **Tirar do som os apps de conversa** vem marcado. Ele tira do som os apps Discord, WhatsApp, Telegram, Skype, Zoom e Teams, se estiverem instalados (`excludeUid` da `AudioPlaybackCaptureConfiguration`, Android 10+).
- As **chamadas de voz** desses apps já nunca iam para a transmissão: elas usam `USAGE_VOICE_COMMUNICATION`, que o Android não entrega à captura. A opção tira também o resto do som deles (sons de entrada, soundboard, vídeos).
- A lista é fixa: o Android 11+ só deixa achar apps declarados em `<queries>` no manifesto (`plugins/pta-controller/android/src/main/AndroidManifest.xml`), e o app não pede a permissão de ver todos os apps. A lista da interface (`CHAT_PACKAGES`) e a do manifesto são conferidas por um teste.
- O plugin aceita só nomes de pacote válidos, no máximo 16 (`safePackages`).
- **iPhone:** o ReplayKit não deixa escolher apps. O som é o do app em execução.

## Testes

- `cargo test stream::audio_target`: nomes válidos e perigosos, escolha contra a fonte, JSON da interface, processo mais alto de um app com vários processos e laço de pais.
- `cargo test stream::audio_win`: a foto dos processos encontra o próprio teste, e o *process loopback* abre (incluindo e excluindo) e mantém o ritmo do silêncio.
- `cargo test stream::tests_tv::the_audio_choice_is_checked_against_the_source`: celular ignora a escolha, tela inteira não tem "só a janela", nomes perigosos são recusados antes de consultar o sistema, app fechado recusa a transmissão.
- `node --test tests/audio-choice.test.mjs`: as mesmas regras dos nomes na interface, a lista digitada, o pedido montado, as preferências salvas e a lista de apps do Android igual à do manifesto.
- **Não testado num jogo de verdade com o Discord aberto.** Roteiro em [historico.md](historico.md#v060-som-só-da-janela-sem-o-discord-e-a-tv-pelo-navegador).
