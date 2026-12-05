# Histórico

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
- Testes do frontend e do `controller.js`.
- Backup e exportação da identidade.
- Criptografia do tráfego na rede local (hoje HTTP simples).
- Limite de tentativas de código por IP.
- Registrar os resultados da verificação manual com celulares.
- Verificar no Linux a dependência do Secret Service (libdbus).
- Os controles de celular ainda não usam a identidade (`Nick#ID`) para nomear o jogador. O nome vem do celular.
