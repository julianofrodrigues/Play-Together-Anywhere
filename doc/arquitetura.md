# Arquitetura

Versão documentada: v0.2.1.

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

## Estrutura de pastas

```
src/                           Frontend do PC (Vue 3, Composition API, TypeScript)
  main.ts                      Entrada; aplica o tema e monta o app
  App.vue                      Escolhe a tela conforme o estado da identidade
  types.ts                     Tipos que espelham as structs do Rust
  styles/tokens.css            Design tokens dos temas (também servido ao celular)
  styles/base.css              Painel, botão e estilos comuns
  composables/
    useTheme.ts                Tema atual, troca e persistência
    useIdentity.ts             Carrega e cria a identidade
    useServerStatus.ts         Consulta o status do servidor a cada 5 s
    useControllers.ts          Slots em tempo real (evento) e ações mover/desconectar
  views/
    OnboardingView.vue         Primeira execução: pede o Nick
    DashboardView.vue          Tela principal
  components/
    ThemeToggle.vue            Botão Escuro / Claro
    ServerStatusCard.vue       Cartão de status do servidor
    PairingDialog.vue          Botão "Conectar Controle Celular" e janela do QR Code
    PlayerSlots.vue            Painel de jogadores P1 a P4 (arrastar, mover, desconectar)
src-tauri/
  Cargo.toml                   Dependências Rust
  tauri.conf.json              Janela, CSP, ícones, build
  capabilities/default.json    Permissões da janela (apenas core:default)
  icons/                       Ícones provisórios
  controller/                  Página do celular (index.html, controller.js, controller.css)
  src/main.rs                  Entrada do executável
  src/lib.rs                   Monta o app, registra estado, comandos e o evento
  src/identity.rs              Identidade e acesso ao cofre
  src/protocol.rs              Pacote binário de 16 bytes
  src/gamepad.rs               Controle virtual Xbox 360 / DualShock 4: ViGEmBus (Windows) ou simulado
  src/controllers.rs           Hub: pareamento, slots, retomada, repasse de entrada
  src/server.rs                Servidor HTTP/WebSocket da rede local
```

## Estado gerenciado pelo Tauri

Registrado em `lib.rs`:

| Estado | Tipo | Função |
| --- | --- | --- |
| Identidade | `IdentityService` | Lê e cria a identidade no cofre |
| Servidor | `LocalServer` | Porta, status e início do pareamento |
| Hub | `Arc<Hub>` | Slots e pareamento, compartilhado com o servidor |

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

Evento `controllers-changed`: payload é um `ControllersSnapshot` completo (`slots`, `pairing`, `backend`). É emitido após cada mudança, com o estado do `Hub` já liberado. Um pacote de entrada só dispara o evento quando a origem muda entre toque e manete, ou quando o modo muda entre XInput e D-Input.

Os tipos TypeScript estão em `src/types.ts` e espelham as structs Rust (campos em camelCase). Ao mudar uma struct, atualize o tipo correspondente.

## Servidor local

- Escuta em `0.0.0.0` na primeira porta livre de 47800 a 47809. Se todas estiverem ocupadas, usa uma porta escolhida pelo sistema.
- Roda numa thread própria (`lan-server`) com runtime Tokio de thread única.
- Rotas: `GET /` (página), `/controller.js`, `/controller.css`, `/tokens.css`, `/health` e `GET /ws` (WebSocket). Qualquer outro caminho dá 404.
- A página do controle é embutida no executável com `include_str!`. Mudar `controller/` exige recompilar.
- `/tokens.css` é o próprio `src/styles/tokens.css` do frontend do PC (`include_str!("../../src/styles/tokens.css")`). Mudar as cores do PC muda as do celular na próxima compilação.
- `server_status` abre uma conexão real com `127.0.0.1:<porta>` para confirmar que o servidor está de pé. O endereço mostrado usa o primeiro IP privado da máquina.
- Se nenhuma porta puder ser aberta, o status mostra "Offline" com a mensagem de erro.

Detalhes do protocolo em [protocolo.md](protocolo.md). Regras de pareamento e slots em [controles.md](controles.md).

## Segurança

- A chave privada da identidade fica só no Rust e no cofre do SO. Nenhum comando a devolve.
- CSP da janela do app restrita a `'self'` e ao canal IPC do Tauri.
- Permissões da janela limitadas a `core:default`.
- O servidor na rede local exige credencial (token do QR, código de 6 dígitos ou chave de retomada) para abrir o WebSocket. A página em si é pública.
- O tráfego na rede local não é criptografado (HTTP e WebSocket simples). Recomendado só em redes de confiança.
- Mais detalhes em [controles.md](controles.md#segurança).

## Configuração da janela

`dragDropEnabled` está `false` em `tauri.conf.json`. Com o valor padrão, o Tauri intercepta arrastar e soltar no Windows e o arrastar de cartões entre slots (HTML5 drag and drop) não funciona.

## Testes

- `cargo test`: backend (inline em cada módulo Rust).
- `npm run test:controller`: página do celular num navegador headless.
  - `tests/controller-ui.test.mjs`: os testes.
  - `tests/support/browser.mjs`: abre o navegador e fala com ele por CDP.

Veja [testes.md](testes.md).
