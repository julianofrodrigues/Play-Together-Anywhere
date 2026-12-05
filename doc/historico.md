# Histórico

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
| Rotas HTTP | `/`, `/controller.js`, `/controller.css`, `/health`, `/ws` | Mais `/tokens.css` |
| Cores do celular | Cópia própria da paleta escura | O `tokens.css` do PC, nos dois temas |
| Fundo do modo claro | `#F3F5F4` / `#FFFFFF` | `#EFEADF` / `#FAF6EE` (creme) |
| Botão pressionado (celular) | `filter: brightness(1.8)` | Preenchido com `--accent` |
| Testes do backend | 22 | 43 |
| Testes da página do celular | Nenhum | 25, num navegador headless (`npm run test:controller`) |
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
