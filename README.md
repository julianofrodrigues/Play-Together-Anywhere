# Play Together Anywhere

**Versão: v0.2.0** (Etapa 2: celular como controle)

## Propósito

Play Together Anywhere é um projeto open-source para jogar junto com amigos em qualquer lugar, sem depender de contas em serviços centralizados. Cada pessoa tem uma identidade que existe só no próprio computador. Ela tem o formato `Nick#4821` e é ligada a um par de chaves criptográficas.

A v0.2.0 transforma até 4 celulares em controles de Xbox para o PC. Para o jogo, cada celular aparece como um controle Xbox 360 com fio comum.

## ⬇️ Baixar e instalar (para quem só quer usar)

Você não precisa instalar Node, Rust nem nada de programação.

1. Abra a página **[Releases](../../releases/latest)** do projeto.
2. Em **Assets**, baixe o arquivo **`Play Together Anywhere_0.2.0_x64-setup.exe`**.
3. Dê dois cliques no arquivo baixado e siga o instalador.
   - Se o Windows mostrar "O Windows protegeu o computador", clique em **Mais informações** e depois em **Executar assim mesmo**. O aviso aparece porque o app ainda não tem assinatura digital paga.
4. Abra o **Play Together Anywhere** pelo menu Iniciar.
5. Para usar o celular como controle nos jogos, instale também o driver **ViGEmBus** (veja [Antes da primeira vez](#antes-da-primeira-vez-só-no-windows-uma-vez-só)).

| Arquivo | Para quem |
| --- | --- |
| `Play Together Anywhere_0.2.0_x64-setup.exe` | **Recomendado.** Instalador comum do Windows |
| `Play Together Anywhere_0.2.0_x64_en-US.msi` | Instalação em empresas ou via política de grupo |
| `Play Together Anywhere 0.2.0 (portatil).exe` | Roda sem instalar. Precisa do WebView2, que já vem no Windows 10 e 11 atualizados |
| `SHA256SUMS.txt` | Opcional: confere se o download não foi corrompido |

Requisitos: Windows 10 ou 11, 64 bits.

## Novidades da v0.2.0

- **Celular como controle.** O celular abre uma página servida pelo próprio PC, na rede local. Não é preciso instalar nenhum app no celular.
- **Pareamento por QR Code.** O botão **Conectar Controle Celular** mostra um QR Code com o endereço do PC e um código temporário da sala.
- **Até 4 jogadores (P1 a P4).** O painel **Jogadores** mostra os celulares conectados em tempo real. Você pode trocar a ordem dos jogadores ou desconectar um celular.
- **Controle Xbox completo na tela:** A, B, X, Y, LB, RB, LT, RT, Start, Select, D-Pad (com diagonais), dois analógicos e os cliques L3/R3. Vários dedos ao mesmo tempo funcionam, e o celular vibra ao apertar um botão (se o aparelho permitir).
- **Manete física no celular.** Se você ligar uma manete Bluetooth ou USB no celular, os botões da tela somem e os comandos da manete vão para o PC. Ao desligar a manete, os botões da tela voltam.

---

## Passo a passo: usar o celular como controle

### Antes da primeira vez (só no Windows, uma vez só)

Os jogos só enxergam os controles se o driver **ViGEmBus** estiver instalado.

1. Baixe o instalador `ViGEmBus_..._x64_x86_arm64.exe` em https://github.com/nefarius/ViGEmBus/releases (a versão mais recente da lista).
2. Abra o arquivo baixado e clique em **Next** até terminar.
3. Reinicie o PC se o instalador pedir.

Sem o driver, o celular conecta normalmente, mas o painel **Jogadores** mostra o aviso "Driver ViGEmBus não encontrado" e os jogos não recebem os comandos.

### Conectar um celular

1. **Ligue o PC e o celular na mesma rede Wi-Fi.** Se o PC estiver no cabo, o celular deve estar no Wi-Fi do mesmo roteador.
2. **Abra o Play Together Anywhere no PC** e clique em **📱 Conectar Controle Celular**.
3. **Na primeira vez, o Windows pode perguntar se o app pode usar a rede.** Marque **Redes privadas** e clique em **Permitir acesso**. Sem isso o celular não consegue falar com o PC.
4. **No celular, abra a câmera e aponte para o QR Code** que apareceu no PC. Toque no link que surgir na tela. (Em alguns Android, use o leitor de QR Code do Google Lens ou do próprio navegador.)
5. **Deite o celular** (modo paisagem). O controle aparece, e no topo da tela você vê qual jogador você é: **P1**, **P2**, **P3** ou **P4**.
6. Repita os passos 4 e 5 em cada celular, até 4 no total.
7. **Feche a janela do QR Code** quando todos tiverem entrado. Depois de fechada, nenhum celular novo consegue entrar até você clicar de novo em **Conectar Controle Celular**.

Na primeira vez que você tocar no controle, o celular tenta entrar em tela cheia. Se não entrar, toque em **Tela cheia** no topo.

### Celular sem câmera ou sem leitor de QR Code

Na janela do QR Code, o PC também mostra um endereço (por exemplo `http://192.168.0.15:47800`) e um **código de 6 números**.

1. Digite o endereço no navegador do celular, exatamente como aparece.
2. Digite o código de 6 números e, se quiser, o seu nome.
3. Toque em **Conectar**.

Se alguém errar o código 5 vezes, o PC troca o código automaticamente. Basta olhar o novo código na tela do PC.

### Usar uma manete Bluetooth ou USB no celular

1. Com o controle já aberto no celular, ligue a manete no celular (pareamento Bluetooth nas configurações do celular, ou cabo USB-OTG).
2. **Aperte qualquer botão da manete.** O navegador só avisa a página depois do primeiro botão apertado.
3. Os botões da tela somem e aparece "Manete conectada". A partir daí, a manete controla o jogo no PC.
4. Ao desligar a manete, os botões da tela voltam sozinhos.

Limitação: por segurança, alguns navegadores (Firefox, por exemplo) só liberam manetes físicas em páginas com HTTPS. Como a página do controle usa HTTP na rede local, nesses navegadores a manete física não é detectada; o controle avisa isso na parte de baixo da tela, e os botões de toque continuam funcionando. No Chrome para Android a detecção funciona.

### Organizar os jogadores no PC

No painel **Jogadores**:

- **Trocar a ordem:** arraste o cartão de um celular para outro slot, ou escolha o slot na lista (P1 a P4) do cartão. Se o slot de destino estiver ocupado, os dois celulares trocam de lugar, e cada celular mostra o novo número no topo da tela.
- **Desconectar:** clique em **Desconectar**. O celular mostra "Desconectado pelo PC". Para voltar, ele precisa ler o QR Code de novo.
- **Etiquetas:** "QR Code" ou "Código" mostra como o celular entrou; "Toque" ou "Manete física" mostra o que ele está usando; "XInput N" mostra o número do controle no Windows.

**Prioridade para quem entrou pelo QR Code:** celulares pareados pelo QR Code ocupam os primeiros slots (P1 primeiro). Os que entraram pelo código de 6 números ocupam os últimos (P4 primeiro). Com os 4 slots cheios, um celular que lê o QR Code toma o lugar do último que entrou pelo código.

### Se algo der errado

| Problema | O que fazer |
| --- | --- |
| O celular não abre a página | Confira se os dois estão na mesma rede Wi-Fi. Redes de visitante e algumas redes públicas bloqueiam a comunicação entre aparelhos. Confira também se o Windows permitiu o app em **Redes privadas** (Painel de Controle > Firewall do Windows Defender > Permitir um aplicativo). |
| O PC tem mais de uma rede (VPN, máquina virtual) | Na janela do QR Code, escolha a rede certa na lista **Rede**. Normalmente é a que começa com `192.168.`. |
| "Código de pareamento inválido ou expirado" | O QR Code vale por 10 minutos. Clique em **Gerar novo** no PC e leia de novo. |
| O Wi-Fi caiu por alguns segundos | O celular reconecta sozinho e volta para o mesmo slot, mesmo depois que o QR Code expirou. |
| O jogo não reage ao controle | Instale o ViGEmBus (veja acima). Alguns jogos só detectam controles conectados antes de abrir: conecte os celulares primeiro e depois abra o jogo. |
| "Sala cheia" | Já há 4 celulares. Desconecte um no painel **Jogadores**. |

---

## Arquitetura

```
src/                         Frontend do PC (Vue 3, Composition API, TypeScript)
  composables/useControllers Slots em tempo real (evento "controllers-changed")
  components/PairingDialog   Botão "Conectar Controle Celular" e janela do QR Code
  components/PlayerSlots     Painel de jogadores P1 a P4
src-tauri/                   Backend (Rust, Tauri v2)
  src/protocol.rs            Protocolo binário de 16 bytes
  src/gamepad.rs             Controle virtual: ViGEmBus (Windows) ou simulado (Linux/macOS)
  src/controllers.rs         Pareamento, slots, prioridade do QR Code
  src/server.rs              Servidor HTTP/WebSocket na rede local
  controller/                Página do controle (HTML/CSS/JS puro, embutida no executável)
  src/identity.rs            Identidade Nick#ID e cofre do SO (v0.1.0)
```

### Servidor na rede local

- Escuta em todas as interfaces (`0.0.0.0`), na primeira porta livre entre **47800 e 47809**. A porta fixa faz o endereço continuar o mesmo entre execuções.
- Rotas: `GET /` (página do controle), `/controller.js`, `/controller.css`, `/health` e `GET /ws` (WebSocket).
- Roda numa thread própria com um runtime Tokio de thread única (axum 0.7).

### Pareamento e segurança

- **Token do QR Code:** 128 bits aleatórios (`OsRng`), gerados a cada clique em **Conectar Controle Celular**. Vale por 10 minutos e deixa de valer quando a janela do QR Code fecha.
- **Código de 6 dígitos:** alternativa ao QR Code, com o mesmo prazo. Após 5 erros, o código é trocado.
- **Chave de retomada:** quem entra recebe uma chave de 128 bits, guardada só na aba do navegador. Ela permite reconectar ao mesmo slot se a rede cair. A chave é ligada à identificação do aparelho e é revogada quando o PC desconecta o celular.
- A página do controle tira o token da barra de endereço logo ao abrir, é servida com `Content-Security-Policy` restritiva e `Referrer-Policy: no-referrer`, e não carrega nada de fora.
- O WebSocket recusa conexões abertas por outros sites (verificação do cabeçalho `Origin`), mensagens acima de 1 KB e conexões que ficam 5 segundos sem enviar nada. Nesse último caso o slot é liberado e o controle virtual é solto.
- O tráfego é HTTP/WebSocket sem criptografia dentro da rede local. Use em redes de confiança (casa), não em Wi-Fi público.

### Protocolo binário (celular → PC)

Cada mensagem binária do WebSocket tem exatamente **16 bytes**, em little-endian:

| Offset | Tamanho | Campo |
| --- | --- | --- |
| 0 | 1 | Versão do protocolo (`0x01`) |
| 1 | 1 | Flags. Bit 0 = estado vem de manete física |
| 2 | 2 | Botões (`u16`, máscara de bits, ver abaixo) |
| 4 | 1 | LT (0 a 255) |
| 5 | 1 | RT (0 a 255) |
| 6 | 2 | LX (`i16`) |
| 8 | 2 | LY (`i16`, positivo = para cima) |
| 10 | 2 | RX (`i16`) |
| 12 | 2 | RY (`i16`, positivo = para cima) |
| 14 | 2 | Sequência (`u16`, só diagnóstico) |

Bits de botão (os mesmos valores do XInput): `0x0001` cima, `0x0002` baixo, `0x0004` esquerda, `0x0008` direita, `0x0010` Start, `0x0020` Select, `0x0040` L3, `0x0080` R3, `0x0100` LB, `0x0200` RB, `0x1000` A, `0x2000` B, `0x4000` X, `0x8000` Y. Os bits `0x0400` (Guide) e `0x0800` são descartados.

O celular envia um pacote quando o estado muda (no máximo um por quadro de tela) e um pacote de "estou vivo" a cada segundo. Pacotes com tamanho ou versão errados são descartados; mais de 50 pacotes inválidos derrubam a conexão.

Mensagens do PC para o celular são JSON em texto: `welcome` (slot e chave de retomada), `slot` (slot mudou), `kicked` (desconectado) e `error` (credencial inválida ou sala cheia).

### Controles virtuais

- **Windows:** cada slot ocupado ganha um controle Xbox 360 virtual no ViGEmBus. Ele é criado quando o celular entra e removido quando sai; antes de remover, todos os botões são soltos.
- **Linux/macOS:** backend simulado, só para desenvolvimento. Ele guarda o último estado recebido e não cria dispositivo real. O painel mostra o aviso "Modo de desenvolvimento".
- O Windows numera os controles virtuais (XInput 1 a 4) pela ordem em que foram criados. Essa numeração pode não ser igual a P1–P4 se você tiver outros controles ligados ou se trocar slots. O cartão de cada jogador mostra o número XInput real.

### Comandos Tauri

`get_identity`, `create_identity`, `server_status`, `pairing_start`, `pairing_stop`, `controllers_snapshot`, `controller_disconnect`, `controller_move`. O backend emite o evento `controllers-changed` com o estado completo dos slots sempre que algo muda.

## Como executar (desenvolvedores)

### 1. Instale os pré-requisitos (uma vez)

| Item | Onde obter |
| --- | --- |
| Node.js **18 ou mais novo** | https://nodejs.org |
| Rust (rustup) | https://rustup.rs |
| Windows: Microsoft C++ Build Tools (carga "Desktop development with C++") e WebView2 | https://tauri.app/start/prerequisites/ |
| Windows: driver ViGEmBus (para os jogos verem os controles) | https://github.com/nefarius/ViGEmBus/releases |
| Linux/macOS | Veja o guia do Tauri. O ViGEmBus não existe nesses sistemas; os controles ficam simulados. |

Depois de instalar o Rust, feche e abra o terminal.

### 2. Rode o app

```bash
npm install
npm run tauri dev
```

A primeira execução baixa e compila as dependências do Rust e pode levar vários minutos.

### 3. Primeiro uso

Digite um Nick (3 a 20 caracteres: letras, números, `_` ou `-`) e clique em **Criar identidade**. Nas próximas vezes o app abre direto na tela principal.

### Gerar o instalador

```bash
npm run tauri build
powershell -ExecutionPolicy Bypass -File scripts\package-release.ps1
```

O primeiro comando gera os instaladores em `src-tauri/target/release/bundle/`. O segundo copia o instalador `.exe`, o `.msi` e a versão portátil para `release/v<versão>/` e gera o `SHA256SUMS.txt`. Para publicar, crie uma Release no GitHub com a tag `v0.2.0` e anexe os arquivos dessa pasta. A pasta `release/` fica fora do Git, porque binários não devem ser versionados.

### Testes do backend

```bash
cd src-tauri
cargo test
```

Os testes cobrem o protocolo de 16 bytes, o pareamento (token, código, retomada, prioridade do QR Code, sala cheia), a troca de slots e um teste ponta a ponta com WebSocket real contra o servidor, usando o backend simulado.

### Editar a página do controle

A página do celular fica em `src-tauri/controller/` e é HTML, CSS e JavaScript puro, sem etapa de build. Ela é embutida no executável com `include_str!`, então qualquer mudança exige recompilar o Rust (o `npm run tauri dev` faz isso sozinho).

## Documentação técnica

Veja a pasta [`doc/`](doc/README.md): arquitetura, controles de celular, protocolo, identidade, temas, testes e histórico.

## Observações

- Os ícones em `src-tauri/icons/` são provisórios. Para gerar o conjunto completo a partir de uma imagem sua, use `npx tauri icon caminho/da/imagem.png`.
- Se você apagar o item `org.playtogetheranywhere.app` do cofre do sistema, uma nova identidade será criada na próxima abertura. A anterior não pode ser recuperada.
- O projeto ViGEmBus foi arquivado pelo autor, mas o instalador continua disponível e funcional no Windows 10 e 11.

## Licença

MIT (informada em `package.json` e `Cargo.toml`). Adicione um arquivo `LICENSE` antes de publicar.
