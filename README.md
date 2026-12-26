# Play Together Anywhere

<p align="center">
  <img src="doc/img/logo.png" alt="Logotipo do Play Together Anywhere" width="160" />
</p>


**Versão: v0.6.0** (o som só da janela transmitida, sem a voz do Discord, e a transmissão para a TV da casa pelo navegador dela). A v0.5.8 trouxe a volta à sala sem perder o controle da tela no Remote Play, o diagnóstico de FPS e atraso no menu rápido e o perfil 🐢 Aparelho leve. A v0.5.7 corrigiu o APK de release, em que os leitores de QR Code fechavam o app, e manteve o Wi-Fi do tablet sem economia de energia enquanto ele assiste. A v0.5.6 trouxe o modo controle direto pelo QR Code, o mouse do PC mais estável no tablet, o APK de release leve e o ícone do app corrigido no Windows. A v0.5.5 trouxe o celular como Host: transmite a tela e o som para o PC ou a TV, o mouse do PC toca a tela do celular e outros celulares viram controles no Hub. O que mudou em cada versão está em [doc/historico.md](doc/historico.md).

**Autor:** Juliano Ferreira Rodrigues. © Juliano Ferreira Rodrigues, licença MIT (veja [Licença](#licença)).

## Propósito

Play Together Anywhere é um projeto open-source para jogar junto com amigos em qualquer lugar, sem depender de contas em serviços centralizados. Cada pessoa tem uma identidade que existe só no próprio computador. Ela tem o formato `Nick#4821` e é ligada a um par de chaves criptográficas.

O app transforma até 4 celulares em controles para o PC. Para o jogo, cada celular aparece como um controle com fio comum: um Xbox 360 ou, se você preferir, um DualShock 4 (PlayStation). Desde a v0.3.0, um amigo também pode entrar na sua sala com o app dele: você manda um convite, o `Nick#ID` dele aparece no seu PC e você escolhe **Aceitar** ou **Recusar**. Desde a v0.4, depois de conectados, qualquer um pode transmitir a janela do jogo e o som para os outros (até 8 amigos ao mesmo tempo), e quem assiste joga com as manetes ligadas ao próprio PC.

## ⬇️ Baixar e instalar (para quem só quer usar)

Você não precisa instalar Node, Rust nem nada de programação.

### No PC (Windows)

1. Abra a página **[Releases](../../releases/latest)** do projeto.
2. Em **Assets**, baixe o arquivo **`Play Together Anywhere_0.6.0_x64-setup.exe`**.
3. Dê dois cliques no arquivo baixado e siga o instalador.
   - Se o Windows mostrar "O Windows protegeu o computador", clique em **Mais informações** e depois em **Executar assim mesmo**. O aviso aparece porque o app ainda não tem assinatura digital paga.
4. Abra o **Play Together Anywhere** pelo menu Iniciar.
5. Para usar o celular como controle nos jogos, instale também o driver **ViGEmBus** (veja [Antes da primeira vez](#antes-da-primeira-vez-só-no-windows-uma-vez-só)).

| Arquivo | Para quem |
| --- | --- |
| `Play Together Anywhere_0.6.0_x64-setup.exe` | **Recomendado.** Instalador comum do Windows |
| `Play Together Anywhere_0.6.0_x64_en-US.msi` | Instalação em empresas ou via política de grupo |
| `Play Together Anywhere 0.6.0 (portatil).exe` | Roda sem instalar. Precisa do WebView2, que já vem no Windows 10 e 11 atualizados |
| `SHA256SUMS.txt` | Opcional: confere se o download não foi corrompido |

**O atalho ficou com o ícone antigo?** Até a v0.5.5, a página de Releases e o pacote de release tinham também instaladores de versões antigas (com o ícone padrão do Tauri), e o Windows guarda o ícone do atalho num cache. Desde a v0.5.6 a release leva só os instaladores da versão, e o instalador `.exe` pede ao Windows para recarregar os ícones. Se o atalho ainda mostrar o ícone antigo (por exemplo, depois de instalar o `.msi`), apague o atalho e crie de novo, ou reinicie o PC.

### No celular ou tablet (Android)

1. Na mesma página **[Releases](../../releases/latest)**, baixe **`Play-Together-Anywhere_0.6.0_arm64-v8a.apk`** (quase todos os aparelhos de 2017 para cá). Aparelhos de 32 bits (como alguns tablets) usam **`Play-Together-Anywhere_0.6.0_armeabi-v7a.apk`**. **Se você instalou a v0.5.6, atualize:** nela o leitor de QR Code fechava o app.
2. Abra o arquivo no aparelho. Na primeira vez o Android pede para permitir **Instalar apps desconhecidos** para o app que abriu o arquivo (Arquivos, Chrome, Drive).
3. Se uma versão de teste (de depuração ou assinada com outra chave) já estiver instalada, desinstale antes: o Android só instala por cima um APK com a mesma assinatura.

Os APKs de release têm cerca de 28,8 MB (`arm64-v8a`) e 22,8 MB (`armeabi-v7a`), medidos na v0.6.0. O de depuração (`--debug`) passa de 1 GB, porque leva os símbolos de depuração e as 4 arquiteturas: use-o só no desenvolvimento.

Requisitos: Windows 10 ou 11, 64 bits. Para transmitir a tela com pouco atraso, uma placa de vídeo com codificador H.264 (NVIDIA GTX 600 ou mais nova, Intel HD Graphics 4000 ou mais nova, AMD Radeon HD 7000 ou mais nova). Sem ela, o app usa o codificador por software do Windows, que pesa mais na CPU.

Quem já usa uma versão anterior pode instalar por cima. A identidade (`Nick#ID`) fica no cofre do Windows e não é apagada. **Use a mesma versão em todos os aparelhos.** As versões 0.5.x conversam entre si, mas as correções só valem com a versão nova nos dois lados. A v0.4.0 não conversa com as versões mais novas.

## Novidades da v0.6.0

As novidades valem no aparelho que **transmite**. Versões 0.5.x continuam conversando com a 0.6.0.

### O som da transmissão sem a voz do Discord

Antes, o PC mandava todo o som que saía nas caixas ou no fone. Quem conversava pelo Discord enquanto transmitia mandava junto a voz dos amigos, e eles se ouviam com atraso. Agora, em **📺 Transmitir**, a etapa **3. Som** tem:

| Escolha | O que vai para quem assiste |
| --- | --- |
| 🎯 **Só o som desta janela** (padrão numa janela) | Só o som do jogo. Discord, música e notificações ficam só com você |
| 🎮 **Som de outro app** | Só o som do app escolhido (para launchers e apps da Microsoft Store, em que o som sai de outro processo) |
| 🔇 **Som do PC sem alguns apps** (padrão na tela inteira) | Tudo, menos o primeiro app aberto da lista (`Discord.exe` já vem nela) |
| 🔊 **Som do PC inteiro** | Como antes |

- Precisa do **Windows 10 versão 2004** ou mais novo (o Windows 10 22H2 atende). Sem isso, a transmissão segue **sem som** e avisa, em vez de mandar o som de tudo.
- O painel da transmissão mostra de onde vem o som e se o app excluído está aberto.
- **No celular (Android 10+):** **Tirar do som os apps de conversa** (Discord, WhatsApp, Telegram, Skype, Zoom e Teams) vem marcado. As chamadas de voz desses apps nunca iam para a transmissão; agora o resto do som deles também não vai.
- Detalhes: [doc/som.md](doc/som.md).

### Transmitir para a TV pelo navegador dela

Sem Miracast e sem instalar nada na TV:

1. No app, abra o painel **📺 TV** e veja o endereço (por exemplo `http://192.168.0.10:47800/tv`).
2. No navegador da TV (na mesma rede), digite o endereço. A TV mostra um **código de 4 dígitos**.
3. No PC, confira o código e clique em **Aceitar**.
4. Em **📺 Transmitir**, marque a TV em **Para quem**. Pode ser só a TV. Se você já estiver transmitindo, ela entra sozinha.
5. Na TV, aperte **OK** em **🔊 Ativar som** e em **⛶ Tela cheia**.

- A página escolhe a rota sozinha. TVs com navegador novo usam **WebRTC**, a mesma tecnologia dos amigos, com 50 a 150 ms de atraso na rede local. TVs antigas usam a **rota compatível (MSE)**, com 200 a 500 ms. Se o WebRTC não mostrar imagem em 8 s, a página troca para a compatível.
- A TV só assiste: ela não manda controle nem mouse. **Desconectar** no painel **📺 TV** tira a TV.
- Na rota compatível, a imagem vai sem criptografia pela rede local. Use em redes de confiança.
- Detalhes, segurança e protocolo: [doc/tv.md](doc/tv.md).

### O que não foi testado

O código foi testado no PC (`cargo test`, testes de Node e `vue-tsc`; veja [doc/testes.md](doc/testes.md)). Não foi testado num jogo com o Discord numa chamada nem numa TV de verdade. O roteiro está em [doc/historico.md](doc/historico.md#o-que-falta-confirmar-num-aparelho).

## Novidades da v0.5.8

Atualize **o PC e o celular**: a correção do controle fica no PC que transmite.

- **Sair da sala e voltar com o controle funcionando.** Ao sair da sala e entrar de novo (ou quando o Wi-Fi piscava), a imagem do Remote Play voltava, mas o controle da tela não mexia mais no jogo: o PC mandava os toques para a conexão antiga do aparelho. Agora ele segue o aparelho, e o convite para a transmissão vai para a conexão nova mesmo quando ela entra antes de a antiga cair.
- **Diagnóstico no menu rápido do Remote Play.** Mostra quantos quadros por segundo chegam, quantos o aparelho decodifica e quantos vão para a tela, além do atraso da rede, do buffer e da decodificação, e diz onde está o gargalo. Veja [doc/remote-play.md](doc/remote-play.md).
- **Perfil 🐢 Aparelho leve.** Para tablets e celulares que não dão conta de 1080p60: imagem de até 1280 px e 8 Mbit/s, sem buffer extra.

## Novidades da v0.5.7

Só o app do celular e do tablet muda. O PC continua igual (a versão sobe para os dois lados ficarem iguais).

- **Leitores de QR Code não fecham mais o app.** Na v0.5.6, no APK de release, abrir **Modo controle → Ler QR Code** ou **Ler QR Code do convite** fechava o app. O release usava o R8 (um otimizador que renomeia e remove classes) e os plugins do Tauri dependem de nomes e de reflexão. Agora o R8 fica desligado no release; o APK fica maior, mas funciona. Explicação e como religar: [doc/mobile.md](doc/mobile.md).
- **Wi-Fi do tablet sem economia de energia ao assistir.** O Remote Play agora segura o Wi-Fi em alto desempenho e baixa latência enquanto está aberto, como o modo controle e a transmissão já faziam. A intenção é reduzir o ping alto e os ~10 FPS que apareceram no tablet.
- **O que não foi confirmado:** a causa do fechamento do app é a explicação mais provável pelo código, mas eu não tinha um aparelho ligado para ler o `logcat`; e o ganho de FPS e ping no tablet precisa ser medido no aparelho. O que testar e o que fazer se persistir: [doc/historico.md](doc/historico.md#v057-correção-do-apk-de-release-leitor-de-qr-code-fechava-o-app-e-wi-fi-sem-economia-ao-assistir).

## Novidades da v0.5.6

### Modo controle direto (só o QR Code, sem conta nem sala)

O app do celular ou tablet vira um controle do PC sem criar a identidade (`Nick#ID`), sem convite e sem entrar na sala de ninguém. É o mesmo QR Code que a página do controle no navegador usa.

1. No PC, clique em **📱 Conectar Controle Celular**.
2. No app, no painel **🎮 Modo controle** (aparece já na tela de boas-vindas e também no painel principal), toque em **📷 Ler QR Code do controle** e aponte para o QR Code do PC. Se a câmera não ler, cole o link que aparece embaixo do QR Code.
3. A tela de controle abre sozinha: toque, manete física (Bluetooth/USB), XInput ou D-Input, vibração e 🔒 Tela bloqueada, como na sala de um amigo. **Desconectar** libera o slot no PC.

- Funciona só na rede local (o app recusa QR Codes que apontem para a Internet). O token do QR Code vale 10 minutos; depois de conectado, se o Wi-Fi piscar, o app volta sozinho para o mesmo slot.
- A sala de um amigo continua igual. O scan do convite (**Ler QR Code do convite**) e o do controle são separados: ler o QR Code errado mostra o que fazer.

### Mouse do PC no tablet: menos atraso e sem cair sozinho

- **O Wi-Fi do tablet não "cochila" mais durante a transmissão.** Com o jogo na frente, o Android colocava o Wi-Fi em economia de energia: os toques chegavam em rajadas (atraso alto) e a conexão podia cair. Agora a transmissão da tela segura o Wi-Fi em modo de alto desempenho e baixa latência, como o modo controle já fazia.
- **O arrastar acompanha o mouse.** Cada trecho do arrastar durava cada vez mais (até 80 ms) por um erro na conta do tempo. Agora dura 16 ms com o mouse andando (48 ms parado). Clicar e arrastar funcionam exatamente como antes.
- **O botão 🖱️ Mouse na tela não some à toa.** O celular avisa a cada 1 s (era 2 s) que o mouse está liberado; o PC só desliga o mouse depois de 6 avisos perdidos seguidos.

### APK de release leve e ícone no Windows

- `scripts\build-apk.ps1` gera o APK de release otimizado, **um por arquitetura** e **assinado**, em `release\v<versão>\android\` (veja [Gerar o APK do Android](#gerar-o-apk-do-android-leve-e-assinado)).
- O atalho da Área de Trabalho usa o ícone novo também em PCs que já tinham uma versão antiga instalada (veja acima).

## Novidades da v0.5.5 (celular Host)

O app do celular agora faz **tudo o que o do PC faz** (receber e transmitir, amigos `Nick#ID`, aprovar convites, slots P1 a P4, Modo Escuro e Modo Claro), mais o que só o celular tem.

### Transmitir a tela do celular para o PC ou a TV

1. No painel **Transmissão de tela**, toque em **📺 Transmitir**, deixe **📱 Tela do celular** marcado e escolha os amigos.
2. O sistema pergunta se você permite gravar ou transmitir a tela. Aceite. Uma notificação **"Transmitindo a tela"** (com o botão **Parar**) fica na barra enquanto durar.
3. No PC (ou no navegador da TV), o amigo vê **"Fulano quer transmitir para você"** e escolhe **🎮 Jogar**. Abra o jogo no celular e jogue.

| | Android | iPhone |
| --- | --- | --- |
| Imagem | `MediaProjection` + codificador H.264 do próprio aparelho (`MediaCodec`, hardware) | `ReplayKit` (extensão de transmissão) + H.264 do aparelho (`VideoToolbox`) |
| Som | Som interno do sistema (`AudioPlaybackCapture`, Android 10+; apps que proíbem a captura ficam mudos) | Som do app em execução (limite do ReplayKit) |
| Como começa | Aviso do sistema ao tocar em Transmitir | Seletor do sistema: toque em **Iniciar transmissão** |
| Mouse do PC toca a tela | ✅ | ❌ (o iOS não deixa nenhum app tocar a tela) |

- **Qualidade (rede local x Internet):** na transmissão, escolha **Automático**, **🏠 Rede local** (20 Mbit/s por amigo) ou **🌐 Internet** (8 Mbit/s). A taxa ainda cai sozinha se o Wi-Fi do amigo perder pacotes. Isto também vale para o PC que transmite.
- **Girar o celular** troca a imagem para a nova orientação sozinha.

### Mouse do PC controlando a tela do celular (jogos touch e tela cheia)

Jogos de toque não têm manete. Com o mouse liberado, quem assiste no PC joga como se fosse o dedo:

1. **No celular (uma vez):** ligue em **Configurações > Acessibilidade** o serviço **Play Together Anywhere (toques)**. Ele só executa toques: não lê a tela e não observa o que você faz (o botão **Abrir Acessibilidade** do app leva até lá).
2. **No celular, durante a transmissão:** marque **🖱️ Permitir que o mouse do PC toque a tela deste celular**. Começa **desligado** em toda transmissão e você desliga quando quiser.
3. **No PC:** no player, aparece o botão **🖱️ Mouse na tela**. Ligado: **clique** = toque, **arrastar** = deslizar, **roda do mouse** = rolar. O ponto clicado é calculado sobre a imagem real do celular (as faixas pretas dos lados são ignoradas), então o toque cai onde o mouse está, em qualquer tamanho de janela.

Só um amigo toca por vez. Se o amigo sair, a conexão cair ou você desligar a permissão, qualquer toque em andamento é solto na hora.

### Hub de controles: celulares como controles do celular Host

Não há painel próprio: o Hub liga sozinho enquanto o celular transmite a tela dele.

- Outros celulares entram pelo convite **Nick#ID**, pelo **QR Code** ou pelo código e viram os controles. Enquanto o celular transmite, o **P1** é dele e quem entra ocupa **P2, P3, P4**. Fora da transmissão, os slots voltam ao normal.
- Eles enviam o toque na tela ou a manete física que estiver ligada a eles.
- **Os botões dos outros jogadores tocam a tela do celular** (com o serviço de Acessibilidade ligado): botões e analógicos viram toques em pontos fixos (layout padrão de jogo em paisagem; o seu próprio layout vai em `pad-touch.json` na pasta de dados do app).
- **Visual do celular:** a tela inicial voltou ao visual anterior (uma coluna com rolagem vertical, sem abas). Só as funções novas foram acrescentadas.
- Jogando no PC pela transmissão, os celulares pareados por QR Code ou código seguem para o jogo do PC sozinhos (**📺 Na transmissão**).
- Aprovar ou recusar quem entra, mudar a ordem dos slots (P1 a P4) e desconectar funcionam como no PC, nos dois temas.

### Limites desta versão (leia antes de usar)

- **Nada disto foi compilado nem testado em aparelhos.** A máquina de desenvolvimento não tem Android SDK/NDK nem Mac. O que foi testado no PC: `cargo test --lib` com 204 testes passando (os 150 anteriores, todos os da versão Desktop, mais 54 novos), 145 testes Node (144 na primeira rodada; o que falhou, o do giroscópio no `controller-ui`, é o teste de navegador que estoura o tempo com a máquina carregada e passa quando roda sozinho) e `vue-tsc --noEmit` sem erros. O código Kotlin e Swift está escrito, mas **não compilado**; espere acertos na primeira compilação (veja [doc/mobile-host.md](doc/mobile-host.md#o-que-foi-e-o-que-não-foi-testado)).
- **iPhone:** a transmissão exige adicionar a extensão ao projeto do Xcode uma vez (passo a passo em [src-tauri/ios-broadcast-extension/README.md](src-tauri/ios-broadcast-extension/README.md)), o app precisa ficar aberto durante a transmissão e o iOS não permite controle por mouse nem mapear controles em toques.
- **Pareamento por Bluetooth** entre celulares não existe nesta versão (a página do controle roda numa WebView, sem acesso ao Bluetooth).
- **Google Play:** serviços de Acessibilidade têm regras próprias na loja. Para publicar lá é preciso declarar o uso; instalando o APK direto não há esse passo.
- **Slots:** o hub tem 4 posições (P1 a P4). Não há P5 em diante.
- **Build e publicação são feitos por você.** A versão **0.5.5** está nos arquivos do projeto (`package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `Cargo.lock`, `tauri.conf.json`, plugin `pta-controller`), e a documentação está atualizada, mas gerar instaladores/APK (`npm run tauri build`, `npm run tauri android build`) e enviar ao repositório (`git commit` e `git push`) ficam com você: o assistente não executa esses passos.

Use a v0.5.5 nos dois lados. Versões antigas conversam com a nova, mas ignoram os recursos novos (os avisos e pedidos novos são mensagens que elas não conhecem).

## Novidades da v0.5.4

**No celular (app):**

- **Você escolhe como jogar.** Depois de entrar na sala, o app fica na tela inicial. No painel da sala aparecem **📺 Jogar com a tela** (o jogo do PC no celular, com o controle por cima) e **🎮 Usar só como controle** (você olha a tela do PC). "Jogar com a tela" fica disponível quando o PC está transmitindo para o celular.
- **Modo PlayStation no app.** Na tela de controle e no menu rápido (**⋮**) do Remote Play, o botão **🎮 XInput (Xbox)** troca para **🎮 D-Input (PS)**: o PC passa a ver um controle DualShock 4 e a tela mostra L1/L2 e △ ○ ✕ □. Vale também para a manete ligada ao celular. O tema **Modo Escuro / Modo Claro** continua no mesmo lugar.
- **Botões menores e centro livre.** Os botões da tela estão cerca de 15% menores, com a mesma transparência, e **Select, Home e Start** ficam no topo.

**Vários controles em vários aparelhos:**

- Um celular **sem o app** que abrir a página do controle de um aparelho que está **assistindo** (pelo QR Code de **Conectar Controle Celular** do tablet ou do PC) joga no PC que transmite. Exemplo: o notebook transmite para o PC e para o tablet; dois controles no PC, um no notebook e um celular pareado no tablet jogam juntos (até 4 jogadores). No PC que transmite, o celular aparece como `Tablet#1234 📱1`.
- O repasse só vale enquanto o player está aberto. Ao minimizar ou sair, o celular volta a ser um controle do próprio aparelho.

**No PC:**

- O botão do aviso de transmissão agora é **🎮 Jogar** (antes, **Assistir**).
- Com o player aberto, a barra de rolagem lateral some.
- **O convite sempre tem QR Code.** Quando o link é longo, o QR Code leva o convite comprimido. Se nem assim couber, o QR Code vale para a mesma rede e o app avisa para enviar o link a quem está na Internet. O link copiado não mudou.

**Menos atraso e FPS mais estável na rede local:**

- A qualidade baixa sozinha quando o Wi-Fi de um aparelho começa a perder pacotes, e volta a subir quando a rede melhora. O PC mostra "rede: até N Mbit/s" ao lado de quem está limitando.
- Menos quadros-chave em rajada (eles derrubavam os FPS no Wi-Fi), o quadro mais novo sempre vai para o codificador, a conversão de cor usa até 4 núcleos e a imagem não espera mais o som.
- O celular pede a resolução da própria tela: um tablet não precisa mais decodificar 2560 px.

Use a v0.5.4 em todos os aparelhos. Com versões antigas tudo continua funcionando, mas sem o repasse dos celulares, sem o pedido de resolução e, nos convites com QR Code comprimido, só na rede local.

## Novidades da v0.5.3 (Remote Play: jogos do PC no celular)

Agora o celular também **mostra o jogo**. O PC transmite a janela do jogo (ou a tela inteira) e o som, e o celular abre tudo em tela cheia, deitado, com pouco atraso. Você joga pelos botões da tela ou por uma manete ligada ao celular. O app do PC continua igual: a transmissão é a mesma da v0.4, e PCs com a v0.5.3 seguem transmitindo e assistindo entre si como antes.

- **Imagem e som:** vídeo H.264 decodificado pelo hardware do celular e som Opus em estéreo.
- **Sem manete:** o controle de Xbox aparece por cima do jogo, meio transparente. Você escolhe a transparência.
- **Com manete (Bluetooth ou USB-C):** os botões da tela somem. Fica só o jogo e, no canto, um indicador discreto com o atraso (ms), os quadros por segundo (FPS) e a rede (**LAN** ou **Internet**). A bolinha fica verde até 40 ms, amarela até 80 ms e vermelha acima disso.
- **Menu rápido:** toque no botão discreto **⋮** na borda direita, ou deslize o dedo da borda direita para dentro. Ali você ajusta a transparência dos botões, troca o perfil de qualidade, liga ou desliga o som, troca o tema ou encerra a stream.
- **Perfis de qualidade:**

| Perfil | Quando usar | O que muda |
| --- | --- | --- |
| ⚡ **Latência mínima** (padrão) | Celular e PC na mesma rede, Wi-Fi 5 GHz | Qualidade máxima, nenhum atraso extra |
| ⚖️ **Equilibrado** | Wi-Fi comum, com engasgos de vez em quando | Até 10 Mbit/s e um pequeno buffer (40 ms) |
| 📶 **Rede fraca** | 4G/5G, ou longe do roteador | Até 4 Mbit/s e buffer de 120 ms |

  O limite de qualidade vale para todos que assistem à mesma transmissão. O PC mostra "pediu até N Mbit/s" ao lado de quem pediu.
- Os temas **Modo Escuro** e **Modo Claro** valem também para os botões e para o menu.

### Passo a passo: jogar os jogos do PC no celular

**No PC (uma vez):** instale o Play Together Anywhere v0.5.3 e o driver **ViGEmBus** (veja [Antes da primeira vez](#antes-da-primeira-vez-só-no-windows-uma-vez-só)). Sem ele, o jogo não recebe os comandos do celular.

1. **Ligue os dois na mesma rede Wi-Fi.** De preferência, ligue o PC por cabo ao roteador e use o Wi-Fi de 5 GHz no celular. Em redes diferentes também funciona (Internet P2P), com um pouco mais de atraso.
2. **Abra o jogo no PC.** Se puder, use o modo **janela** ou **janela sem bordas** do jogo. Isso facilita a captura.
3. **Coloque o celular na sala do PC:**
   1. No PC, clique em **🤝 Convidar amigo** e depois em **Criar convite**.
   2. No celular, toque em **📷 Ler QR Code do convite** e aponte para o QR Code do PC. Depois toque em **Entrar na sala**.
   3. No PC, clique em **Aceitar** no cartão com o `Nick#ID` do celular. Para não precisar disso da próxima vez, marque o celular como confiável.
   4. O celular mostra o seu jogador (por exemplo **P1**). (v0.5.4) Ele fica na tela inicial: no painel da sala, escolha **📺 Jogar com a tela** (depois do passo 4) ou **🎮 Usar só como controle**.
4. **Transmita o jogo para o celular (no PC):**
   1. No painel **Transmissão de tela**, clique em **📺 Transmitir**.
   2. Escolha a janela do jogo, ou **Tela inteira**.
   3. Marque o celular na lista e confirme.
5. **Aceite no celular:** aparece o aviso **"Fulano quer transmitir para você"**. Toque em **🎮 Jogar no celular**. O jogo abre em tela cheia, deitado.
   - Se aparecer **🔊 Tocar para ativar o som**, toque nele. Alguns celulares só liberam o som depois de um toque.
6. **Jogue:**
   - **Pelos botões da tela:** eles ficam por cima do jogo. Para enxergar melhor, abra o menu (**⋮**) e diminua a **Opacidade dos botões**.
   - **Por uma manete:** pareie a manete no Bluetooth do celular, ou ligue-a na porta USB-C (com adaptador OTG, se precisar). Os botões da tela somem na hora. Se a manete desligar, eles voltam.
7. **Se travar ou engasgar:** abra o menu e troque para **⚖️ Equilibrado** ou **📶 Rede fraca**. Se a conexão cair, o app tenta reconectar sozinho até 5 vezes. Depois disso aparece **↻ Reconectar**.
8. **Para parar:** no menu, toque em **⏹ Encerrar stream**. Você continua na sala, na tela inicial. Para jogar de novo enquanto o PC estiver transmitindo, toque em **📺 Jogar com a tela** no painel da sala (ou em **▶ Voltar à transmissão**, no painel **Transmissão de tela**). No PC, **⏹ Parar transmissão** encerra para todos.

**Limites desta versão:**
- O PC transmite em H.264. O celular está pronto para HEVC (H.265), mas o PC ainda não envia nesse formato.
- O app do celular ainda não foi compilado nem testado em aparelhos. É preciso o Android SDK/NDK, e um Mac para o iPhone. Veja [doc/mobile.md](doc/mobile.md).
- No iPhone a tela não gira sozinha: deite o aparelho.
- O celular envia uma manete por vez.

Detalhes técnicos: [doc/remote-play.md](doc/remote-play.md).

## Novidades da v0.5.2 (controle no celular)

Ao entrar na sala de um amigo pelo app do celular, a **tela de controle** abre sozinha. O app do PC não mudou.

- **Sem manete:** aparece um controle de Xbox completo na tela (gatilhos, dois analógicos, D-Pad, A/B/X/Y, Select, Home e Start). Dá para apertar vários botões ao mesmo tempo, e o celular vibra de leve a cada botão (desligue em **📳 Vibração**).
- **Com manete:** ligue uma manete ao celular por **Bluetooth** ou **cabo USB-C (OTG)**. Os botões da tela somem e aparece um cartão com o nome da manete, a conexão, a bateria (se a manete informar) e o seu jogador (P1 a P4). A partir daí, só a manete comanda.
- **A manete desligou?** Os botões da tela voltam na hora, e você continua no mesmo jogador.
- **Tela bloqueada (Android):** enquanto você estiver na sala, aparece a notificação **"Controle Ativo - Play Together Anywhere"**. Ela mantém a conexão com o PC funcionando mesmo com a tela bloqueada, e ao acender a tela o controle aparece por cima do bloqueio, sem precisar da senha. Só o controle aparece: para fechá-lo ou sair da sala, o celular pede o desbloqueio (PIN ou digital), e o resto do app fica protegido.
- **🔒 Tela bloqueada / Economia OLED (Android e iPhone):** a tela fica preta, com o brilho no mínimo, e não aceita toques. A manete continua funcionando, e a bateria dura mais. Para sair, **toque e segure na tela por 3 segundos**.
- Os temas **Modo Escuro** e **Modo Claro** valem também para o controle.

### Como usar o controle no celular

1. Entre na sala de um amigo (QR Code, link ou **Reconectar**) e espere o dono do PC aceitar.
2. A tela de controle abre deitada. **Sem manete**, jogue pelos botões da tela.
3. **Com manete**, ligue-a ao celular:
   - **Bluetooth:** coloque a manete em modo de pareamento e pareie em **Configurações → Bluetooth** do celular.
   - **Cabo:** ligue a manete na porta USB-C (se ela tiver cabo USB-A, use um adaptador OTG).
4. Para jogar com a tela "desligada", toque em **🔒 Tela bloqueada**. Para voltar, toque e segure por 3 segundos.
5. **✕ Fechar** volta para a tela inicial sem sair da sala (o botão **🎮 Abrir controle** traz o controle de volta). **Sair da sala** desconecta.

Na primeira vez, o Android pode pedir permissão para **mostrar notificações**. Permita: é a notificação "Controle Ativo". Sem ela o controle funciona igual, só sem o aviso.

**Limites desta versão:**
- Com a tela realmente apagada (botão de ligar), o Android não entrega os botões da manete a nenhum app. A conexão e o seu jogador continuam, e os comandos voltam assim que a tela acende. Para jogar sem olhar a tela, use **🔒 Tela bloqueada**.
- No iPhone não existe controle com a tela bloqueada: use **🔒 Tela bloqueada**. A versão para iPhone ainda não foi compilada nem testada (precisa de um Mac).
- O celular envia uma manete por vez (a primeira conectada).
- A bateria da manete só aparece no Android 12 ou mais novo e se a manete informar.

Detalhes técnicos: [doc/controle-adaptativo.md](doc/controle-adaptativo.md).

## Novidades da v0.5.1-mobile-base (app no celular)

O Play Together Anywhere agora também é um **app de celular (Android e iOS)**. É o mesmo app do PC, com as mesmas telas, o mesmo `Nick#ID`, os mesmos convites e os mesmos temas, só com o layout ajustado para o toque. Nada mudou no app do PC: ele continua com o mesmo visual e o mesmo comportamento, e PC e celular conversam entre si.

### O que o app do celular faz

| Recurso | PC | Celular |
| --- | --- | --- |
| Identidade `Nick#ID`, guardada no cofre do aparelho | ✅ cofre do Windows | ✅ Keystore (Android) / Keychain (iOS) |
| Criar convite (link e QR Code) | ✅ | ✅ |
| Entrar na sala colando o link | ✅ | ✅ |
| **Ler o QR Code do convite com a câmera** | — | ✅ |
| **Abrir o app direto pelo convite** | — | ✅ |
| Aceitar ou recusar quem pede para entrar | ✅ | ✅ |
| Amigos confiáveis | ✅ | ✅ |
| Rede local (LAN Direta) e Internet P2P | ✅ | ✅ |
| Jogadores P1–P4 (mudar a ordem, desconectar) | ✅ | ✅ |
| Modo Escuro e Modo Claro | ✅ | ✅ |
| Assistir à transmissão de um amigo | ✅ | ✅ |
| Transmitir a tela e criar controles virtuais para os jogos | ✅ Windows | ❌ (o jogo roda no PC) |

Como na versão do PC, a identidade existe só no aparelho: **não há conta nem servidor na nuvem**. Se você desinstalar o app no Android, o `Nick#ID` é apagado junto e um novo precisa ser criado.

### Como usar no celular

1. **Instale e abra o app.** Na primeira vez, escolha um Nick (3 a 20 letras, números, `_` ou `-`). O app cria o seu `Nick#1234` e o guarda no cofre do celular.
2. **Entrar na sala de um amigo pelo QR Code:**
   - **Com a câmera do celular:** aponte a câmera para o QR Code que aparece no PC do amigo (janela **Convidar amigo**) e toque no aviso para abrir o Play Together Anywhere. O app abre já com **"Convite recebido de Fulano#1234"**.
   - **Pelo próprio app:** no painel **Entrar na sala de um amigo**, toque em **📷 Ler QR Code do convite**. Na primeira vez, permita o uso da câmera.
   - Toque em **Entrar na sala**. O app nunca entra sozinho: sem o seu toque, nada acontece. **Descartar** apaga o convite recebido.
3. **Entrar com um link recebido por mensagem:** toque no link `pta1:…` (o app abre sozinho) ou copie e cole no campo do painel.
4. **Aprovação:** o dono da sala vê o seu `Nick#ID` e toca em **Aceitar**. Depois disso aparece o seu número de jogador (por exemplo **P2**).
5. **Convidar alguém a partir do celular:** toque em **🤝 Convidar amigo** e depois em **Criar convite**. Mostre o QR Code ou toque em **Copiar link**. Os pedidos de entrada aparecem como cartões com **Aceitar** e **Recusar**, como no PC.
6. **Jogadores:** no painel **Jogadores**, use o seletor **P1–P4** de cada controle para mudar a ordem (no celular ele substitui o "arrastar") e **Desconectar** para tirar alguém.
7. **Tema:** o botão no topo alterna entre **Modo Escuro** e **Modo Claro**. A escolha fica salva.

Use o celular e o PC na **mesma rede Wi-Fi** para a LAN Direta. Em redes diferentes vale a Internet P2P, com o código de resposta, como entre dois PCs.

### Para quem compila

O guia técnico (projetos Android/iOS, Deep Links, App Links, cofre e verificação) está em [doc/mobile.md](doc/mobile.md). Resumo:

```powershell
npm install
npm run tauri android init   # uma vez; precisa do Android SDK, NDK e JDK 17
npm run tauri android dev    # roda no emulador ou no celular ligado por USB
npm run tauri ios init       # só no macOS com Xcode
npm run tauri ios dev
```

**Situação desta versão:** o código do celular está pronto, e o app do PC foi recompilado e testado (build do frontend, testes JS e `cargo test`; detalhes em [doc/mobile.md](doc/mobile.md#verificação)). A compilação e o teste em aparelhos Android e iPhone ainda não foram feitos, porque exigem o Android SDK/NDK e um Mac. Os links `https://…/join/…` (App Links e Universal Links) só funcionam depois que os arquivos de verificação forem publicados num domínio; o link `pta1:` dos QR Codes já funciona sem isso.

## Novidades da v0.4.4

- **Fechar o jogo encerra a transmissão.** Com uma **janela** escolhida, fechar o jogo ou o app transmitido encerra a transmissão para todos, inclusive quando o app trocou para a tela inteira por causa da tela cheia exclusiva. Com **Tela inteira**, nada muda: a transmissão continua mostrando o monitor.
- **Minimizar deixa a tela preta e sem som.** Com a janela do jogo minimizada, quem assiste vê tela preta e não ouve som. Imagem e som voltam quando a janela volta. Se o app trocou para a tela inteira, a tela também fica preta quando outro programa fica em primeiro plano, para nada além do jogo aparecer.
- **Correção: botão segurado no P1.** Segurar R2 (ou qualquer botão) no P1 de quem assiste chegava ao jogo como vários cliques. Agora o aperto é contínuo.
- **Assinatura e versão no rodapé** do app.

## Novidades da v0.4.3

- **Jogo em tela cheia exclusiva:** se a janela escolhida não entregar imagem (tela preta para quem assiste), o app troca sozinho para a tela inteira e avisa.
- **Manete física de quem assiste:** sem drift no analógico (zona morta radial) e sem o P1 alternando entre "toque" e "física". Cada manete mantém a posição (P1 continua P1) se o cabo falhar por um instante.
- **Retomada:** o player reconecta sozinho quando a conexão cai ou a imagem congela. A transmissão da tela inteira sobrevive a trocas de modo de vídeo (jogo entrando em tela cheia, UAC, tela bloqueada).
- **Registro de falhas:** se o app fechar sozinho, a causa fica em `logs\pta.log` (veja [Onde ficam os dados](#onde-ficam-os-dados)). Um erro na captura, no codificador ou no áudio encerra só a transmissão, e não o app.

## Novidades da v0.4.1

- **Escolher a janela.** Ao clicar em **📺 Transmitir**, você escolhe a janela do jogo numa lista. Antes, a v0.4.0 transmitia sempre a tela inteira.
- **Vários amigos ao mesmo tempo.** Na mesma janela, você marca para quem transmitir (até 8). A imagem é capturada e codificada uma vez só; cada amigo recebe a própria cópia e controla o jogo com os próprios slots.
- **Esc não tira mais você da transmissão.** Ele só minimiza o player, e o botão **▶ Voltar à transmissão** traz a imagem de volta na hora. **Sair da transmissão** agora é um botão separado, e mesmo depois de sair dá para voltar enquanto o amigo transmitir.
- **Reconectar.** Se a conexão cair, o player oferece **↻ Reconectar**.
- **Convidar durante a transmissão.** O painel mostra quem está assistindo, quem saiu e quem ainda não foi convidado, com os botões **Convidar** e **Convidar de novo**.
- **Correção:** o painel passava para **Ao vivo** um instante depois do primeiro quadro já ter sido enviado; agora o aviso vem antes.

## Recursos da transmissão (v0.4)

- **Transmitir uma janela para vários amigos ao mesmo tempo.** No painel **Transmissão de tela**, o botão **📺 Transmitir** abre uma janela em que você escolhe **o que** transmitir (a janela do jogo ou a tela inteira) e **para quem** (um ou mais amigos conectados). Funciona nos dois sentidos: o dono da sala transmite para os amigos, e um amigo pode transmitir para os outros.
- **Só a janela escolhida.** Com uma janela escolhida, só ela vai para os amigos, mesmo se outra janela (WhatsApp, navegador, notificações) ficar por cima dela.
- **Só para quem já foi autorizado.** A transmissão só pode ser oferecida a um par que já passou pelo convite e pela aprovação do Nick#ID (ou que é confiável). Quem recebe vê o aviso "Fulano quer transmitir para você" e escolhe **Jogar** (até a v0.5.3, **Assistir**) ou **Recusar**.
- **Saiu sem querer? Volta.** **Esc** só minimiza o player: a conexão continua aberta e o botão **▶ Voltar à transmissão** traz a imagem de volta na hora. Mesmo depois de **Sair da transmissão**, dá para voltar enquanto o amigo estiver transmitindo.
- **Captura de baixa latência.** Uma janela é capturada com **Windows Graphics Capture**; a tela inteira, com **DXGI Desktop Duplication**. Os dois leem a imagem que o Windows compõe, então funcionam com jogos DirectX, Vulkan e OpenGL e com emuladores, sem mexer no processo do jogo.
- **Vídeo H.264 pela placa de vídeo.** O app usa o codificador de hardware da GPU (NVENC, Quick Sync ou AMF) pelo Media Foundation do Windows. Se a GPU não tiver codificador, usa o codificador por software do Windows. O painel mostra qual está em uso.
- **Som do sistema em Opus.** Tudo o que sai nas caixas ou no fone do PC que transmite (WASAPI em modo loopback) vai junto, codificado em Opus a 48 kHz, estéreo.
- **Player em tela cheia.** Quem assiste vê a tela do amigo em tela cheia, com métricas discretas opcionais no canto (**F2**): FPS, latência estimada em ms e modo **LAN** ou **Internet**.
- **As suas manetes controlam o jogo do amigo.** Até 4 manetes ligadas ao PC de quem assiste viram controles virtuais no PC que transmite (um slot P1–P4 para cada uma), pelo mesmo ViGEmBus dos celulares.

**Limitações atuais (v0.4.4):**

- O cursor do mouse não aparece na transmissão. Na opção **Tela inteira**, só o monitor principal.
- Um PC transmite uma coisa por vez (para até 8 amigos) e assiste a um amigo por vez.
- A imagem é codificada uma vez para todos: se um dos amigos estiver pela Internet, todos recebem a qualidade da Internet. O upload cresce com o número de amigos (veja [Qualidade e banda](#4-qualidade-e-banda)). O app ainda não reduz a taxa sozinho quando a Internet fica lenta.
- Com a janela minimizada, os amigos veem tela preta e não ouvem som até você restaurá-la. O player deles ainda não mostra o motivo.
- Jogos que fecham e recriam a janela ao trocar de modo de vídeo encerram a transmissão de janela, como se tivessem sido fechados. Nesses jogos, use **Tela inteira**.
- Só as manetes vão para o PC que transmite. Teclado e mouse de quem assiste não são enviados.
- A captura e a codificação só existem no Windows. Num PC com Linux ou macOS (modo de desenvolvimento) dá para assistir, mas não para transmitir.
- Testado pelo autor em dois PCs na mesma rede local, com jogo em tela cheia e manetes físicas USB. Pela Internet entre redes diferentes, ainda não foi testado.

## Novidades da v0.3.0

- **Convidar amigo.** O botão **🤝 Convidar amigo** gera um link (e um QR Code) de convite. Cada convite vale por 10 minutos e para uma entrada.
- **Aprovação pelo Nick#ID.** Quando o amigo pede para entrar, o app dele envia o `Nick#ID` assinado com a chave dele. No seu PC aparece um cartão com o Nick#ID, a impressão digital da chave e os botões **Aceitar** e **Recusar**.
- **Amigos confiáveis.** Ao aceitar, você pode marcar **Confiar neste amigo**. Da próxima vez ele entra sem cartão. A lista fica no seu PC e você remove quem quiser.
- **Rede local primeiro (LAN Direta).** O app do amigo procura o seu PC na rede local. Se encontrar, conecta direto pelo IP local e mostra o indicador verde **LAN Direta**.
- **Internet P2P.** Se os dois estiverem em redes diferentes, a conexão passa a ser ponta a ponta (WebRTC), com servidores STUN públicos, e mostra **Internet P2P**. Servidor TURN é opcional.
- **Indicador em cada jogador.** O painel **Jogadores** mostra o tipo de conexão (**LAN Direta** ou **Internet P2P**) dos amigos.

**Limitações da v0.3.0:**

- Pela Internet, o amigo precisa enviar um **código de resposta** ao dono do PC, que o cola no app (não há servidor de sinalização). Na rede local não precisa de nada disso.
- O amigo usa o app no computador dele e controla com uma manete ligada a ele (layout padrão). Ainda não há controle por toque na tela do app.
- A conexão pela Internet foi testada com dois pares WebRTC no mesmo PC. Atravessar roteadores reais (STUN) e o uso de TURN ainda não foram testados em redes diferentes.
- A interface nova (cartão Aceitar/Recusar, janela de convite, painel do amigo) foi compilada e checada por tipos, mas ainda não foi aberta numa janela do app em execução.

## Novidades da v0.2.1

- **Modo PlayStation (D-Input).** No topo do controle, o botão **🎮 XInput (Xbox)** troca para **🎮 D-Input (PS)**. Os botões da tela passam a mostrar △ ○ ✕ □, e o PC passa a ver o celular como um controle DualShock 4.
- **Botão Home** no centro do controle. Ele funciona como o botão do meio de um controle de verdade: na Steam, abre o overlay.
- **Tema claro ou escuro no celular**, com o botão **🌙 Escuro** / **☀️ Claro** no topo.
- **Cores iguais no PC e no celular.** O modo claro ficou com fundo creme, mais confortável para os olhos. No modo escuro do celular, os botões ganharam contorno vermelho. No modo PlayStation, os destaques ficam azuis.
- **Correção:** a tela não pisca mais ao segurar RB ou L3, e o braço de baixo do D-Pad responde em toda a área.
- **Manetes Bluetooth com os botões certos.** Os botões da manete ligada ao celular agora correspondem aos da tela. Há perfis prontos (inclusive para a Ace Pocket/AceGamer no modo Switch) e uma **calibração** que funciona com qualquer manete.

## Recursos da v0.2.0

- **Celular como controle.** O celular abre uma página servida pelo próprio PC, na rede local. Não é preciso instalar nenhum app no celular.
- **Pareamento por QR Code.** O botão **Conectar Controle Celular** mostra um QR Code com o endereço do PC e um código temporário da sala.
- **Até 4 jogadores (P1 a P4).** O painel **Jogadores** mostra os celulares conectados em tempo real. Você pode trocar a ordem dos jogadores ou desconectar um celular.
- **Controle Xbox completo na tela:** A, B, X, Y, LB, RB, LT, RT, Start, Select, D-Pad (com diagonais), dois analógicos e os cliques L3/R3. Vários dedos ao mesmo tempo funcionam, e o celular vibra ao apertar um botão (se o aparelho permitir).
- **Manete física no celular.** Se você ligar uma manete Bluetooth ou USB no celular, os botões da tela somem e os comandos da manete vão para o PC. Ao desligar a manete, os botões da tela voltam.

---

## Passo a passo: jogar com um amigo (Nick#ID)

Aqui o amigo usa o **app Play Together Anywhere no computador dele**, não o navegador do celular. Os dois precisam ter criado uma identidade (`Nick#ID`) na primeira abertura. O PC de quem recebe (o **host**) é o que roda o jogo e precisa do ViGEmBus (veja [Antes da primeira vez](#antes-da-primeira-vez-só-no-windows-uma-vez-só)).

### 1. Convidar um amigo (no PC do host)

1. Clique em **🤝 Convidar amigo** e depois em **Criar convite**.
2. Copie o **link** (começa com `pta1:`) com o botão **Copiar link** e mande ao amigo por mensagem. O QR Code mostra o mesmo link.
3. O convite vale por **10 minutos** e para **uma entrada**. Para outro amigo, use **Novo convite**. Para anular um convite, use **Cancelar convite**.
4. Se o PC conseguiu falar com os servidores STUN, a janela mostra que a conexão pela **Internet** está disponível. Se não conseguiu, o convite só funciona para quem estiver na mesma rede local.

### 2. Entrar na sala (no PC do amigo)

1. No painel **Entrar na sala de um amigo**, cole o link e clique em **Entrar**.
2. O app mostra o que está fazendo: procura o PC na rede local, conecta e aguarda a aprovação.
3. Depois de aceito, aparece o seu número de jogador (por exemplo **P2**) e o indicador do tipo de conexão.
4. Para jogar, ligue uma manete ao computador do amigo (USB ou Bluetooth) e aperte um botão. O app envia os comandos dela ao PC do host. Só funcionam manetes que o navegador reconhece com o layout padrão, como as de Xbox e PlayStation.
5. Para sair, clique em **Sair da sala**.

### 3. Aceitar ou recusar (no PC do host)

Quando o amigo pede para entrar, um cartão aparece no canto superior direito do app:

- **Nick#ID** do amigo, por exemplo `Ana#4821`;
- **Impressão digital** (os 16 primeiros caracteres da chave pública dele). Se você quiser ter certeza de que é a pessoa certa, peça a ele que leia a impressão digital que aparece em **Sua identidade**;
- o indicador **LAN Direta** ou **Internet P2P**;
- a caixa **Confiar neste amigo** (desligada por padrão).

Clique em **Aceitar** para liberar um slot ao amigo ou em **Recusar** para barrá-lo. Você tem 2 minutos para decidir. Passado esse tempo, o pedido é recusado sozinho. Recusar não gasta o convite: o link continua valendo até acabar o prazo.

O Nick#ID só aparece depois que o app confere a assinatura criptográfica dele. Quem tenta usar o Nick#ID de outra pessoa, sem ter a chave dela, é barrado antes de o cartão aparecer.

### 4. Amigos confiáveis (reconexão rápida)

- Se você marcar **Confiar neste amigo** ao aceitar, o Nick#ID e a chave dele ficam salvos no seu PC, no painel **Amigos confiáveis**. Nas próximas vezes ele entra **sem cartão**. A assinatura é conferida em toda conexão.
- Um amigo confiável que está na **mesma rede local** pode usar o botão **Reconectar** da lista **Salas em que você já entrou** e entrar sem novo convite.
- Pela **Internet** é preciso um convite novo a cada vez, porque a conexão ponta a ponta precisa de uma nova troca de códigos (veja abaixo). O cartão de aprovação não aparece se ele for confiável.
- Para tirar alguém da lista, clique em **Remover**. Também é possível apagar o arquivo `trust.json` (veja [Onde ficam os dados](#onde-ficam-os-dados)).

### 5. Como o app escolhe entre rede local e Internet

Ao usar um convite, o app do amigo tenta nesta ordem:

1. **LAN Direta (indicador verde).** O app envia uma pergunta por **UDP broadcast** (porta 47810) na rede local: "quem tem este convite?". Se o PC do host estiver na mesma rede, ele responde com a porta do servidor. O app do amigo conecta direto pelo IP local, sem passar pela Internet. A pergunta leva só um resumo (hash) do convite, não o convite.
2. **Internet P2P.** Se ninguém responder em cerca de 2 segundos, o app usa **WebRTC**: os dois PCs descobrem o endereço público de cada um com **servidores STUN públicos** e se conectam ponta a ponta. Tudo é criptografado pelo WebRTC.

Como o app não usa nenhum servidor nosso, os dois lados trocam os dados da conexão **à mão**, uma vez:

1. O link do convite já traz os dados do host (a "oferta").
2. O app do amigo gera um **código de resposta** (começa com `pta1a:`) e mostra na tela. O amigo clica em **Copiar código** e envia ao host.
3. O host cola o código na janela **Convidar amigo**, em **Código de resposta do amigo**, e clica em **Conectar**.
4. A conexão se completa e o cartão de aprovação aparece, igual ao caso da rede local.

O convite pela Internet funciona com a maioria dos roteadores domésticos. Alguns tipos de rede (por exemplo, algumas redes de operadoras de celular e redes corporativas) bloqueiam a conexão direta. Nesses casos use um servidor **TURN**, que repassa o tráfego quando a conexão direta falha (veja a seção a seguir).

### 6. Configurar um servidor TURN (opcional)

Sem configuração, o app usa apenas STUN público (`stun.l.google.com`, `stun1.l.google.com` e `stun.cloudflare.com`). Para usar o seu STUN ou TURN, crie o arquivo `network.json` na pasta de dados do app (veja [Onde ficam os dados](#onde-ficam-os-dados)) **no PC do host e no do amigo**:

```json
{
  "stunServers": ["stun:stun.l.google.com:19302"],
  "turnServers": [
    {
      "urls": ["turn:turn.exemplo.com:3478"],
      "username": "usuario",
      "credential": "senha"
    }
  ]
}
```

- Todos os campos são opcionais. Um campo ausente usa o padrão. `"stunServers": []` desliga o STUN.
- Só endereços que começam com `stun:` ou `stuns:` (STUN) e `turn:` ou `turns:` (TURN) são aceitos. Entradas inválidas são ignoradas.
- O arquivo é lido a cada convite criado ou usado. Não precisa reiniciar o app.
- **A senha do TURN fica em texto puro nesse arquivo.** Use uma credencial só para este fim, de preferência temporária.
- Um servidor TURN enxerga o volume e os horários do tráfego, mas não o conteúdo, que continua criptografado de ponta a ponta.

### Onde ficam os dados

Na pasta de dados do app: no Windows, `%APPDATA%\org.playtogetheranywhere.app\`.

| Arquivo | Conteúdo |
| --- | --- |
| `trust.json` | Amigos confiáveis (para o host) e salas conhecidas (para o amigo). Só tem nomes e chaves públicas, nada secreto. |
| `network.json` | Opcional. Servidores STUN e TURN. |
| `logs\pta.log` | Registro de falhas (v0.4.3): início e fim de cada execução e a causa, se o app fechar sozinho. Ao passar de 512 KB, vira `pta.log.old`. Nada sai do PC. |

A chave privada do `Nick#ID` continua só no cofre do Windows (veja [Observações](#observações)).

### Problemas comuns ao convidar amigos

| Problema | O que fazer |
| --- | --- |
| "Este convite expirou" | O convite vale por 10 minutos. Crie um novo. |
| "Convite inválido, usado ou expirado" | Cada convite vale para uma entrada. Crie outro, ou o host cancelou este. |
| "Não encontrei o PC na rede local e este convite não permite conexão pela Internet" | O PC do host não conseguiu falar com os servidores STUN quando criou o convite (sem Internet ou bloqueado por firewall). Peça um convite novo depois de resolver isso. |
| O app do amigo mostra "Envie o código de resposta" e fica parado | É o passo da Internet P2P. Envie o código ao host e peça que ele o cole em **Convidar amigo**. O código expira em 5 minutos. |
| A conexão pela Internet não completa | Provavelmente o roteador de um dos lados bloqueia a conexão direta. Configure um servidor TURN nos dois PCs. |
| Os dois estão na mesma casa, mas aparece **Internet P2P** | A rede bloqueia o broadcast entre aparelhos (rede de visitantes, roteadores com "isolamento de clientes"), ou o Windows bloqueou a porta UDP 47810. Permita o app em **Redes privadas** no Firewall do Windows. |
| "O PC que respondeu não é o do convite" | A identidade do PC que respondeu não bate com a do convite. Não tente de novo com esse link. Confirme com o host. |
| "A assinatura do Nick#ID não confere" | O app do amigo enviou dados adulterados ou de outra versão. Atualize os dois para a mesma versão. |
| "Você precisa de um convite para entrar nesta sala" | Você não está na lista de confiáveis do host. Peça um convite. |
| Nada acontece ao apertar botões da manete | Com a janela do app em foco, aperte um botão na manete: o navegador só libera a manete depois do primeiro botão. Use uma manete com layout padrão (Xbox, PlayStation). |

---

## Passo a passo: transmitir o jogo para os amigos (v0.4.4)

Quem **transmite** é o PC onde o jogo está rodando. Quem **assiste** vê o jogo em tela cheia e joga com as manetes ligadas ao próprio PC. Uma transmissão pode ir para vários amigos ao mesmo tempo, cada um da sua casa. Não importa quem é o dono da sala: qualquer um pode transmitir.

### Antes de transmitir

1. **Os PCs precisam estar conectados pelo app**, como na seção anterior: você convidou cada amigo (**um convite por amigo**), e eles entraram e foram aceitos (ou são confiáveis). Os amigos conectados aparecem no painel **Transmissão de tela**.
2. **No PC que transmite, instale o ViGEmBus** (veja [Antes da primeira vez](#antes-da-primeira-vez-só-no-windows-uma-vez-só)). Sem ele a imagem chega, mas as manetes de quem assiste não controlam o jogo.
3. **Rode o jogo em tela cheia sem borda ("Borderless") ou em janela**, se o jogo oferecer. No Windows 10 e 11 a tela cheia exclusiva também costuma funcionar, mas a troca de modo pode pausar a imagem por um instante.
4. Na primeira transmissão, o Windows pode perguntar se o app pode usar a rede. Marque **Redes privadas** (e **Redes públicas**, se for transmitir pela Internet numa rede marcada como pública) e clique em **Permitir acesso**.

### 1. Começar a transmitir (no PC do jogo)

1. Abra o jogo (ou o emulador).
2. No painel **Transmissão de tela**, clique em **📺 Transmitir**.
3. **Escolha o que transmitir.** A lista mostra as janelas abertas, com o nome do programa (por exemplo `RetroArch.exe`). Clique na janela do jogo. Se ele não aparecer, clique em **↻ Atualizar lista**. A opção **🖥️ Tela inteira** transmite o monitor principal todo, inclusive notificações e outras janelas.
4. **Escolha para quem.** Todos os amigos conectados já vêm marcados; desmarque quem não deve assistir. A janela mostra o upload estimado.
5. Clique em **📺 Transmitir**.

O painel mostra **🔴 Ao vivo**, a janela transmitida, a resolução, o codificador (por exemplo `NVIDIA H.264 Encoder MFT (GPU)`) e a situação de cada amigo: **convidado**, **conectando…**, **assistindo** ou **saiu**.

- **Convidar mais alguém** durante a transmissão: clique em **Convidar** ao lado do amigo (precisa estar conectado à sala). Para quem saiu, **Convidar de novo**.
- **Encerrar para todos:** **⏹ Parar transmissão**. Com uma janela escolhida, a transmissão também acaba quando você fecha o jogo. Com **Tela inteira**, ela continua até você parar.
- **Pausar a imagem:** minimize a janela transmitida. Os amigos veem tela preta e sem som até você restaurá-la. Com **Tela inteira**, minimizar não muda nada.
- Se um amigo sair ou cair, a transmissão continua para os outros.

Só a janela escolhida vai para os amigos, sem o cursor do mouse, mesmo se outra janela ficar por cima. O **som** vai inteiro: tudo o que o PC toca (inclusive avisos de outros programas). Silencie o que você não quer que eles ouçam.

### 2. Assistir (no PC do amigo)

1. Aparece no canto da tela o aviso **"Fulano#1234 quer transmitir para você"**.
2. Clique em **Assistir** para abrir o player em tela cheia, ou em **Recusar**.
3. Ligue as manetes (USB ou Bluetooth) e **aperte um botão em cada uma**: o app só enxerga uma manete depois do primeiro botão. A barra de baixo mostra quantas manetes estão ligadas.
4. Cada manete vira um jogador no PC de quem transmite: a primeira ocupa um slot (P1–P4), a segunda outro. São 4 slots no total, somando os de todos os amigos e celulares. Se você já está na sala como jogador, a primeira manete continua no mesmo slot.
5. Se o som não começar, clique em **🔊 Ativar som**.

| Tecla ou botão | O que faz |
| --- | --- |
| **F2** ou **Métricas** | Liga ou desliga as métricas no canto superior esquerdo. A escolha fica salva |
| **Esc** ou **Minimizar** | **Esconde** o player sem sair: a conexão continua, as suas manetes param de mandar comandos (o seu personagem fica parado) e o som continua tocando |
| **▶ Voltar à transmissão** | Aparece embaixo da tela e no painel enquanto o player estiver minimizado. Traz a imagem de volta na hora, em tela cheia |
| **Sair da transmissão** | Fecha a conexão. Enquanto o amigo continuar transmitindo, o painel mostra **▶ Voltar à transmissão** para entrar de novo (leva alguns segundos para reconectar) |
| **↻ Reconectar** | Aparece se a conexão cair. Pede uma conexão nova a quem transmite |
| Mexer o mouse | Mostra a barra de baixo (ela some sozinha depois de 2,5 s) |

Só as manetes vão para o PC de quem transmite. O teclado e o mouse continuam no seu PC.

### 3. O que as métricas mostram

| Métrica | Significado |
| --- | --- |
| **FPS** | Quadros por segundo que chegam e são mostrados. A transmissão vai até 60 FPS. Com a tela parada (um menu sem animação), o FPS cai, porque só são enviados quadros novos |
| **ms** | Atraso estimado entre a tela do amigo e a sua: metade da ida e volta da rede, mais o tempo de espera no buffer de recepção, mais a decodificação. Não inclui a captura e a codificação no outro PC (alguns ms com GPU) |
| **LAN** / **Internet** / **Internet (TURN)** | Por onde a imagem está passando: direto pela rede local, pela Internet ponta a ponta ou por um servidor TURN |
| Resolução, **RTT** e **perdas** | Tamanho da imagem recebida, ida e volta da rede em ms e pacotes de vídeo perdidos no último segundo |

### 4. Qualidade e banda

| Rota | Vídeo | Áudio | Resolução |
| --- | --- | --- | --- |
| Rede local | H.264, 20 Mbit/s, até 60 FPS | Opus, 128 kbit/s | Tela inteira até 2560 px de largura. Acima disso (4K), metade |
| Internet | H.264, 8 Mbit/s, até 60 FPS | Opus, 96 kbit/s | Até 1920 px de largura. Acima disso, metade |

- A rota vem da conexão com cada amigo: **LAN Direta** usa a qualidade da rede local. Como a imagem é codificada uma vez para todos, **se pelo menos um amigo estiver pela Internet, todos recebem a qualidade da Internet**.
- **Cada amigo recebe a própria cópia**, então o upload de quem transmite soma todos: 3 amigos pela Internet são **cerca de 25 Mbit/s de upload**. Com menos, a imagem trava e as métricas mostram perdas. Nesse caso, transmita para menos amigos ou use cabo de rede.
- A captura e a codificação acontecem uma vez só, não importa quantos amigos assistem: a CPU e a GPU não pesam mais com cada amigo.
- O vídeo e o som vão direto de um PC para o outro, criptografados pelo WebRTC (DTLS-SRTP). Os mesmos STUN e TURN de `network.json` são usados (veja [Configurar um servidor TURN](#6-configurar-um-servidor-turn-opcional)).

### Problemas comuns na transmissão

| Problema | O que fazer |
| --- | --- |
| O botão **📺 Transmitir** está apagado | Nenhum amigo está conectado agora. Entre na sala do amigo (ou convide-o) de novo. |
| O jogo não aparece na lista de janelas | Clique em **↻ Atualizar lista**. Janelas minimizadas aparecem marcadas: restaure o jogo antes. Se ainda não aparecer, use **Tela inteira**. |
| Os amigos veem a tela preta | Se a janela estiver minimizada, é o esperado: restaure o jogo. Jogos em tela cheia exclusiva não entregam imagem à captura de janela, e em até 4 s o app troca sozinho para a tela inteira, com um aviso. Para transmitir só a janela, mude o jogo para **Borderless** (tela cheia sem borda) ou modo janela. |
| "A janela transmitida foi fechada" | O jogo foi fechado ou reiniciado. Abra o jogo de novo e comece outra transmissão. |
| "Não foi possível capturar a tela" | Outro programa pode estar usando a captura da tela (alguns gravadores fazem isso), ou a tela está bloqueada. Feche o outro programa, desbloqueie o PC e tente de novo. |
| Apertei Esc e o jogo sumiu | O player só foi minimizado. Clique em **▶ Voltar à transmissão**, embaixo da tela ou no painel. |
| A imagem congela por um instante ao abrir o jogo ou mudar a resolução | É a troca de modo de vídeo. A captura volta sozinha. Use o jogo em **Borderless** para evitar. |
| Aparece "(software)" ao lado do codificador | A placa de vídeo não tem codificador H.264 ou o driver não o oferece ao Windows. Atualize o driver da placa de vídeo. Enquanto isso, a transmissão funciona, mas usa mais CPU. |
| "Transmitindo sem som" | O Windows não tem uma saída de som ativa. Ligue as caixas ou o fone e transmita de novo. |
| O player fica em "Conectando…" ou mostra "A conexão com o PC do amigo falhou" | Pela Internet, o roteador de um dos lados pode bloquear a conexão direta. Configure um servidor TURN nos dois PCs. Na rede local, confira se o Firewall do Windows permitiu o app. |
| A imagem chega, mas as manetes não fazem nada no jogo | Instale o ViGEmBus no PC que transmite. Veja também se o painel **Jogadores** dele tem slot livre (são 4 no total, somando celulares e amigos). Alguns jogos só detectam controles conectados antes de abrir. Com o player minimizado, as manetes não mandam comandos. |
| As manetes controlam o jogo duas vezes ou no slot errado | Saia da transmissão e volte. O app solta os botões ao minimizar e ao sair. |
| "O amigo já está assistindo outra transmissão" | Cada PC assiste a uma transmissão por vez. O amigo precisa sair da outra antes. |
| Muito atraso pela Internet | Veja o **RTT** nas métricas. Acima de 80 ms, o atraso vem da distância ou da rede, não do app. Feche downloads e streaming nos dois PCs. |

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

### Botões do topo do controle

| Botão | O que faz |
| --- | --- |
| **🎮 XInput (Xbox)** / **🎮 D-Input (PS)** | Escolhe como o PC enxerga o seu celular: controle de Xbox ou de PlayStation. Veja "Xbox ou PlayStation?" abaixo. |
| **🌙 Escuro** / **☀️ Claro** | Troca as cores do controle. |
| **Vibração** | Liga ou desliga a vibração ao apertar os botões (só aparece se o celular vibrar). |
| **Tela cheia** | Esconde as barras do navegador. |

O celular lembra as suas escolhas para a próxima vez.

### Xbox ou PlayStation?

- **XInput (Xbox)** é o padrão e funciona com quase todos os jogos de PC. Use este modo se estiver em dúvida.
- **D-Input (PS)** faz o PC ver um controle de PlayStation 4. Use quando o jogo mostra os ícones do PlayStation, quando o jogo só aceita controle DirectInput, ou quando você prefere os símbolos △ ○ ✕ □ na tela.

Para trocar, toque no botão do topo. O PC desconecta o controle antigo e conecta o novo em menos de um segundo, e o celular continua no mesmo slot (P1, P2…). Alguns jogos só percebem a troca se você voltar ao menu ou reiniciar o jogo.

Os botões ficam no mesmo lugar nos dois modos. No modo PlayStation, os destaques que eram verdes ficam azuis.

| Xbox | PlayStation |
| --- | --- |
| A / B / X / Y | ✕ / ○ / □ / △ |
| LB / RB | L1 / R1 |
| LT / RT | L2 / R2 |
| L3 / R3 | L3 / R3 |
| Select / Start | Select / Start (o jogo recebe Share / Options) |
| Home | Home (o jogo recebe o botão PS) |

### Botão Home

O botão redondo no centro, entre Select e Start, é o botão do meio de um controle de verdade (o botão Xbox ou o botão PS).

- **Na Steam**, ele abre o overlay da Steam durante o jogo (ou o Big Picture, se a Steam estiver aberta sem jogo). No modo D-Input, a Steam só usa o botão PS se a opção **Configurações > Controle > Suporte a controle PlayStation** estiver ativada.
- **No Windows**, o botão do Xbox também pode abrir a **Xbox Game Bar**. Se isso atrapalhar, desative a Game Bar em **Configurações > Jogos > Xbox Game Bar**.
- **Com uma manete física** ligada ao celular, o Android pode usar o botão do meio da manete para ações do sistema. Nesse caso o botão não chega ao PC. Isso depende do celular.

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
4. **Confira os botões.** Embaixo de "Perfil de botões", a linha "Apertado agora" mostra qual botão da tela cada botão da manete está acionando. O botão de baixo da manete deve aparecer como **A** (ou **✕** no modo PlayStation).
5. Ao desligar a manete, os botões da tela voltam sozinhos.

#### Se os botões da manete saírem trocados

Muitas manetes Bluetooth (principalmente as pequenas, com botões no estilo do Nintendo Switch) avisam os botões numa ordem diferente da padrão. Há duas soluções, e as duas ficam salvas no celular para essa manete:

- **Escolher um perfil pronto.** Em **Perfil de botões**, escolha:
  - **Layout Switch / Ace Pocket**: para manetes com A à direita e B embaixo, como a Ace Pocket (AceGamer) no modo N-S. O app já escolhe este perfil sozinho quando o nome da manete contém "AceGamer" ou "Ace Pocket".
  - **HID genérico (Android/Linux)** ou **DirectInput genérico**: para manetes que o navegador não reconhece.
  - **Padrão (W3C)**: para voltar ao normal.
- **Calibrar (funciona com qualquer manete).**
  1. Toque em **Calibrar / Remapear** e não toque na manete enquanto aparecer "Medindo o repouso…" (meio segundo).
  2. O celular pede um botão de cada vez ("Aperte na manete o botão que deve ser A, o de baixo no losango"). Aperte o botão da manete que você quer para aquele botão da tela e solte.
  3. Se a manete não tiver aquele botão (por exemplo, Home), toque em **Pular**.
  4. No fim, aparece "Calibração salva" na lista de perfis. Os botões que você pulou continuam como estavam. Para desfazer, escolha outro perfil ou toque em **Esquecer esta manete**.

#### Descobrir o que a manete envia (diagnóstico)

No painel "Manete conectada" e na calibração, a linha **Diagnóstico** mostra, ao vivo, o que a manete está mandando para o celular:

- `b8`, `b21`… são botões (o número é o índice que o navegador usa);
- `a6=+1.00` é um eixo (gatilhos analógicos costumam aparecer assim);
- "Sensores ignorados" são eixos de giroscópio ou acelerômetro, que mexem sozinhos.

Aperte Select, Start, L2/ZL e R2/ZR, um de cada vez, e veja se aparece algo:

- **Aparece:** calibre (veja abaixo) e o app passa a usar aquele índice.
- **Aparece em "Outra manete":** a manete está se apresentando como dois dispositivos. Anote o que aparece e nos avise.
- **Nada aparece:** o botão não está chegando ao navegador. O próprio celular usa o botão (por exemplo, Select como "Voltar") ou o navegador o descarta. Tente trocar o modo da manete (X-Input ↔ Switch/N-S), atualizar o Chrome ou usar outro navegador.

#### Se só os gatilhos traseiros (L2/R2, ZL/ZR ou LT/RT) não funcionam

1. Toque em **Calibrar só L2/R2 (ZL/ZR)**. Tudo o mais na manete continua como está.
2. Aperte o gatilho traseiro **esquerdo** até o fim e **solte**. A tela mostra "Agora solte." enquanto você segura. O gatilho só é registrado depois de solto.
3. Faça o mesmo com o gatilho traseiro **direito**.
4. Confira em "Apertado agora": com os gatilhos soltos, nada deve aparecer.

Funciona tanto com gatilhos que a manete envia como botão quanto com os que ela envia como eixo, inclusive os que ficam "ao contrário" (repouso em +1).

Durante a calibração, nada é enviado ao jogo.

Limitação: por segurança, alguns navegadores (Firefox, por exemplo) só liberam manetes físicas em páginas com HTTPS. Como a página do controle usa HTTP na rede local, nesses navegadores a manete física não é detectada; o controle avisa isso na parte de baixo da tela, e os botões de toque continuam funcionando. No Chrome para Android a detecção funciona.

### Organizar os jogadores no PC

No painel **Jogadores**:

- **Trocar a ordem:** arraste o cartão de um celular para outro slot, ou escolha o slot na lista (P1 a P4) do cartão. Se o slot de destino estiver ocupado, os dois celulares trocam de lugar, e cada celular mostra o novo número no topo da tela.
- **Desconectar:** clique em **Desconectar**. O celular mostra "Desconectado pelo PC". Para voltar, ele precisa ler o QR Code de novo.
- **Etiquetas:**
  - "QR Code" ou "Código" mostra como o celular entrou.
  - "Toque" ou "Manete física" mostra o que ele está usando.
  - "XInput (Xbox)" ou "D-Input (PS4)" mostra o tipo de controle que o PC está simulando.
  - "XInput N" mostra o número do controle no Windows (só no modo Xbox).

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
| O jogo não reage depois de trocar Xbox/PlayStation | Volte ao menu do jogo ou reinicie o jogo. Alguns jogos só procuram controles quando abrem. |
| Os gatilhos traseiros (L2/R2, ZL/ZR) da manete não respondem ou disparam sozinhos | Toque em **Calibrar só L2/R2 (ZL/ZR)** e aperte e solte cada gatilho. |
| Select, Start ou os gatilhos não fazem nada, nem na calibração | Veja a linha **Diagnóstico** ao apertar o botão (veja "Descobrir o que a manete envia"). Se aparecer algo, calibre. Se nada aparecer, o celular ou o navegador não está repassando o botão. |
| Os botões da manete física saem trocados | Escolha outro **Perfil de botões** ou toque em **Calibrar / Remapear** (veja "Se os botões da manete saírem trocados"). |
| A manete física não é detectada | Aperte um botão da manete com a página aberta. Use o Chrome no Android. Se ainda assim não aparecer, o navegador não libera manetes nesta página (veja a limitação acima). |
| "O PC não conseguiu trocar o tipo de controle" | Verifique se o ViGEmBus está instalado e atualizado. Enquanto isso, volte para **XInput (Xbox)**. |
| O botão Xbox abre a Xbox Game Bar | Desative a Game Bar em **Configurações > Jogos > Xbox Game Bar**, ou use o modo **D-Input (PS)**. |

---

## Arquitetura

```
src/                         Frontend do PC (Vue 3, Composition API, TypeScript)
  composables/useControllers Slots em tempo real (evento "controllers-changed")
  components/PairingDialog   Botão "Conectar Controle Celular" e janela do QR Code
  components/PlayerSlots     Painel de jogadores P1 a P4
src-tauri/                   Backend (Rust, Tauri v2)
  src/protocol.rs            Protocolo binário de 16 bytes
  src/gamepad.rs             Controle virtual Xbox 360 ou DualShock 4: ViGEmBus (Windows) ou simulado
  src/controllers.rs         Pareamento, slots, prioridade do QR Code
  src/server.rs              Servidor HTTP/WebSocket na rede local
  controller/                Página do controle (HTML/CSS/JS puro, embutida no executável)
    gamepad-map.js           Normalização de manetes físicas: perfis, calibração, sanitização
  src/identity.rs            Identidade Nick#ID, assinatura Ed25519 e cofre do SO (v0.1.0; assinatura na v0.3.0)
  src/auth.rs                Diálogo assinado de entrada por Nick#ID (v0.3.0)
  src/invite.rs              Link de convite (pta1:) e código de resposta (pta1a:)
  src/peers.rs               Host: convites, cartão Aceitar/Recusar, amigos confiáveis
  src/friend.rs              Cliente: usar um convite, LAN primeiro e depois Internet
  src/discovery.rs           Descoberta na LAN por UDP broadcast (porta 47810)
  src/rtc.rs                 Internet P2P com WebRTC (STUN público, TURN opcional)
  src/transport.rs           Canal comum a WebSocket (LAN) e WebRTC (Internet)
  src/trust.rs               Pares confiáveis e salas conhecidas (trust.json)
  src/stream/                Transmissão de tela e som (v0.4)
    mod.rs                   Pares autorizados, transmissão com vários amigos, sair/voltar, comandos Tauri
    media.rs                 Captura + codificação uma vez, trilhas H.264 e Opus compartilhadas
    sender.rs                Uma conexão WebRTC por amigo e o canal "input" das manetes dele
    capture_win.rs           Tela inteira (DXGI Desktop Duplication) e cópia GPU -> CPU
    wgc_win.rs               Uma janela (Windows Graphics Capture) e a lista de janelas
    convert.rs               BGRA -> NV12 (BT.709), com redução 2x opcional
    encoder_win.rs           H.264 pelo Media Foundation: GPU primeiro, software depois
    audio_win.rs             Som do sistema por WASAPI loopback
    opus.rs                  Codificador Opus (unsafe-libopus, sem compilador C)
    pacer.rs                 Quadros de áudio de 10 ms alinhados ao relógio
```

Frontend novo da v0.3.0: `InviteDialog`, `JoinRequestCards` (o cartão Aceitar/Recusar), `FriendRoom`, `TrustedPeers` e `ConnectionBadge` (indicador LAN Direta / Internet P2P), em `src/components/`.

Frontend novo da v0.4: `StreamPanel` (botão **Transmitir**, quem está assistindo, aviso **Assistir / Recusar** e **Voltar à transmissão**), `StreamSetupDialog` (escolher a janela e os amigos), `StreamPlayer` (tela cheia, métricas, minimizar, reconectar e envio das manetes), `useStream.ts` e `streamMetrics.ts`.

### Transmissão de tela (v0.4.1)

```
PC que transmite                                                     PCs que assistem (1 a 8)
Janela: Windows Graphics Capture ┐
Tela:   DXGI Desktop Duplication ┴> BGRA -> NV12 -> H.264 (MFT GPU) ─┐   uma conexão WebRTC por amigo,
WASAPI loopback -> PCM 48 kHz -> quadros de 10 ms -> Opus ───────────┼── as mesmas trilhas para todos ──> WebView2
ViGEmBus <- hub de controles <- canal "input" de cada amigo <────────┘                     Gamepad API -> canal "input"
```

- **Sinalização pela sessão já autenticada.** Oferta (`streamOffer`), resposta (`streamAnswer`), saída (`streamLeave`), volta (`streamJoin`) e fim (`streamStop`) são mensagens JSON na mesma conexão em que o Nick#ID foi conferido (WebSocket na LAN ou canal de dados WebRTC na Internet). Um PC só aceita uma oferta que chega por uma sessão autenticada, e só oferece a uma delas. Não há servidor de sinalização nem código para colar.
- **Nos dois sentidos.** As sessões dos dois lados (`peers.rs` para o dono da sala, `friend.rs` para quem entrou) se registram no `StreamService`. Por isso qualquer um pode transmitir. Um PC transmite uma fonte por vez (para até 8 amigos) e assiste a um amigo por vez.
- **Vários amigos, uma codificação.** A captura e o H.264/Opus rodam uma vez (`media.rs`). As trilhas `TrackLocalStaticSample` entram em todas as conexões, e o webrtc-rs copia cada pacote RTP para cada amigo. Um amigo novo pede um quadro-chave ao conectar. Se um amigo pela Internet entra numa transmissão da rede local, a taxa do codificador cai para a da Internet sem reiniciar (`CODECAPI_AVEncCommonMeanBitRate`).
- **Só a janela escolhida.** O id da janela vem do frontend e é conferido de novo contra a lista de janelas visíveis antes de abrir a captura. O próprio app não aparece na lista. A borda amarela do Windows 11 e o cursor ficam desligados.
- **Quem assiste aceita.** A oferta só vira imagem depois de **Assistir**. Ofertas com SDP inválido ou acima de 64 KB são recusadas. Cada oferta vale para uma conexão.
- **Sair e voltar.** Minimizar (Esc) só esconde o player: a conexão continua e as manetes mandam um pacote neutro. **Sair** fecha a conexão e manda `streamLeave`; o PC que transmite libera os slots daquele amigo e mantém o lugar dele. **Voltar** manda `streamJoin`, e só quem foi convidado para aquela transmissão recebe uma oferta nova.
- **Vídeo.** H.264 perfil Baseline (sem quadros B), CBR, `AVLowLatencyMode`, quadro-chave a cada 2 s e quando o receptor pede (PLI/FIR do RTCP). Os codificadores de hardware do Media Foundation são assíncronos e são atendidos pelos eventos `METransformNeedInput` / `METransformHaveOutput`. Entre a captura e o codificador há uma fila de 1 quadro: se o codificador atrasa, o quadro velho é descartado em vez de acumular atraso. Com a tela parada, o último quadro é reenviado a cada 1 s.
- **Áudio.** WASAPI loopback no formato 48 kHz estéreo float (o Windows converte com `AUTOCONVERTPCM`), quadros de 10 ms alinhados ao relógio (silêncio quando nada toca, descarte acima de 100 ms adiantado) e Opus com FEC e DTX.
- **Player.** O `RTCPeerConnection` do WebView2 recebe as trilhas e as mostra num `<video>`, com `jitterBufferTarget = 0` para o menor buffer possível. As métricas vêm de `getStats()` a cada segundo.
- **Manetes.** O canal de dados `input` é sem ordem e sem retransmissão: um pacote perdido é substituído pelo próximo, e o estado é reenviado a cada 100 ms. Cada mensagem tem 17 bytes: o número da manete local (0 a 3) e o pacote de 16 bytes do protocolo dos celulares. Cada manete ocupa um slot do hub no PC que transmite (`PairMethod::Friend`); se quem assiste já é jogador daquela sala, a manete 1 usa o slot que ele já tem. Ao fechar a transmissão, esses slots são liberados.

### Servidor na rede local

- Escuta em todas as interfaces (`0.0.0.0`), na primeira porta livre entre **47800 e 47809**. A porta fixa faz o endereço continuar o mesmo entre execuções.
- Rotas: `GET /` (página do controle), `/controller.js`, `/gamepad-map.js`, `/controller.css`, `/tokens.css` (a mesma paleta do app do PC), `/health` e `GET /ws` (WebSocket).
- Roda numa thread própria com um runtime Tokio de thread única (axum 0.7).

### Pareamento e segurança

- **Token do QR Code:** 128 bits aleatórios (`OsRng`), gerados a cada clique em **Conectar Controle Celular**. Vale por 10 minutos e deixa de valer quando a janela do QR Code fecha.
- **Código de 6 dígitos:** alternativa ao QR Code, com o mesmo prazo. Após 5 erros, o código é trocado.
- **Chave de retomada:** quem entra recebe uma chave de 128 bits, guardada só na aba do navegador. Ela permite reconectar ao mesmo slot se a rede cair. A chave é ligada à identificação do aparelho e é revogada quando o PC desconecta o celular.
- A página do controle tira o token da barra de endereço logo ao abrir, é servida com `Content-Security-Policy` restritiva e `Referrer-Policy: no-referrer`, e não carrega nada de fora.
- O WebSocket recusa conexões abertas por outros sites (verificação do cabeçalho `Origin`), mensagens acima de 1 KB e conexões que ficam 5 segundos sem enviar nada. Nesse último caso o slot é liberado e o controle virtual é solto.
- Contra excesso de pacotes:
  - O celular envia no máximo um pacote a cada 16 ms (cerca de 60 por segundo).
  - O PC aplica no máximo 120 pacotes por segundo por conexão. Acima disso, guarda só o mais recente e o aplica no segundo seguinte, para que o último estado (por exemplo, "soltou o botão") nunca se perca.
- O parâmetro `mode` só aceita `xinput` ou `dinput`. Cada celular pode trocar de modo no máximo uma vez por segundo, para não fazer o PC criar e remover controles virtuais sem parar.
- O tráfego é HTTP/WebSocket sem criptografia dentro da rede local. Use em redes de confiança (casa), não em Wi-Fi público.

### Segurança dos convites e do Nick#ID (v0.3.0)

- **Assinatura Ed25519.** O amigo prova que tem a chave privada do `Nick#ID` assinando uma mensagem que inclui um número aleatório (nonce) novo que o host envia a cada conexão. Uma mensagem copiada não vale em outra conexão (sem repetição). A chave privada nunca sai do cofre do sistema.
- **O host também prova quem é.** O link do convite carrega a chave pública do host. O app do amigo só segue se o host assinar o diálogo com essa mesma chave, então outro PC na rede não consegue se passar pelo host.
- **O token do convite não trafega.** Só um resumo SHA-256 do token com o nonce vai pela rede. O token tem 128 bits aleatórios, vale por 10 minutos e é de uso único.
- **O Nick#ID é um nome escolhido pela pessoa.** Dois usuários podem escolher o mesmo `Nick#ID`. O que identifica de verdade é a **chave** (impressão digital no cartão). A lista de confiáveis guarda Nick#ID **e** chave: se alguém aparecer com o mesmo nome e outra chave, não é tratado como confiável e o cartão aparece.
- **Limites.** No máximo 5 convites abertos, 8 pedidos pendentes e 16 diálogos de identificação ao mesmo tempo. O diálogo precisa terminar em 10 segundos. Mensagens do diálogo acima de 4 KB são recusadas.
- **A resposta à descoberta por broadcast não é confiável sozinha.** Quem conecta sempre confere a assinatura do host. O host só responde à descoberta se o convite existe e está ativo (ou se o procurado é um amigo confiável), e no máximo 20 respostas por segundo.
- **Na LAN o tráfego não é criptografado**, como já era com os celulares: a assinatura garante *quem* entrou, não esconde o conteúdo. Na Internet P2P o WebRTC criptografa o tráfego (DTLS).
- **Quem decide é o dono do PC.** Nenhum amigo ocupa slot antes de **Aceitar**, a menos que esteja na lista de confiáveis.
- **O arquivo `trust.json` não é secreto, mas não é protegido contra alteração.** Quem tiver acesso à sua conta do Windows pode editá-lo. Para esse caso, use o cofre do sistema e uma conta protegida.

### Protocolo binário (celular → PC)

Cada mensagem binária do WebSocket tem exatamente **16 bytes**, em little-endian:

| Offset | Tamanho | Campo |
| --- | --- | --- |
| 0 | 1 | Versão do protocolo (`0x01`) |
| 1 | 1 | Flags. Bit 0 (`0x01`) = manete física. Bit 1 (`0x02`) = modo D-Input. Os demais são ignorados |
| 2 | 2 | Botões (`u16`, máscara de bits, ver abaixo) |
| 4 | 1 | LT (0 a 255) |
| 5 | 1 | RT (0 a 255) |
| 6 | 2 | LX (`i16`) |
| 8 | 2 | LY (`i16`, positivo = para cima) |
| 10 | 2 | RX (`i16`) |
| 12 | 2 | RY (`i16`, positivo = para cima) |
| 14 | 2 | Sequência (`u16`, só diagnóstico) |

Bits de botão (os mesmos valores do XInput): `0x0001` cima, `0x0002` baixo, `0x0004` esquerda, `0x0008` direita, `0x0010` Start, `0x0020` Select, `0x0040` L3, `0x0080` R3, `0x0100` LB, `0x0200` RB, `0x0400` Home (Guide/PS), `0x1000` A, `0x2000` B, `0x4000` X, `0x8000` Y. O bit `0x0800` é descartado. A v0.2.1 passou a usar o bit Home e o bit D-Input, que antes eram ignorados, e manteve a versão `0x01`, porque um pacote da v0.2.0 tem o mesmo significado de antes.

No modo D-Input, o PC converte o estado para o DualShock 4: A→✕, B→○, X→□, Y→△, LB/RB→L1/R1, LT/RT→L2/R2 (analógico e digital), Select→Share, Start→Options, Home→PS, D-Pad→chapéu de 8 direções, eixos `i16`→`0..255` com o Y invertido.

O celular envia um pacote quando o estado muda (no máximo um por quadro de tela) e um pacote de "estou vivo" a cada segundo. Pacotes com tamanho ou versão errados são descartados; mais de 50 pacotes inválidos derrubam a conexão.

Mensagens do PC para o celular são JSON em texto: `welcome` (slot e chave de retomada), `slot` (slot mudou), `mode` (resultado de uma troca XInput/D-Input), `kicked` (desconectado) e `error` (credencial inválida ou sala cheia).

### Controles virtuais

- **Windows:** cada slot ocupado ganha um controle virtual no ViGEmBus: Xbox 360 no modo XInput, DualShock 4 no modo D-Input. Ele é criado quando o celular entra e removido quando sai. Ao trocar de modo, o controle do slot é substituído pelo do outro tipo. Antes de remover qualquer controle, todos os botões são soltos.
- **Linux/macOS:** backend simulado, só para desenvolvimento. Ele guarda o último estado recebido e não cria dispositivo real. O painel mostra o aviso "Modo de desenvolvimento".
- O Windows numera os controles virtuais (XInput 1 a 4) pela ordem em que foram criados. Essa numeração pode não ser igual a P1–P4 se você tiver outros controles ligados ou se trocar slots. O cartão de cada jogador mostra o número XInput real.

### Comandos Tauri

`get_identity`, `create_identity`, `server_status`, `pairing_start`, `pairing_stop`, `controllers_snapshot`, `controller_disconnect`, `controller_move`.

Convites (host): `invite_create`, `invite_cancel`, `invite_submit_answer`, `peers_snapshot`, `peer_decide`, `peer_untrust`.
Entrar na sala (amigo): `friend_join`, `friend_reconnect`, `friend_leave`, `friend_input`, `friend_status`, `friend_hosts`, `friend_forget_host`.
Transmissão de tela (v0.4.1): `stream_snapshot`, `stream_sources`, `stream_start` (desde a v0.6.0 com o argumento opcional `audio`), `stream_invite`, `stream_stop`, `stream_viewer_offer`, `stream_viewer_answer`, `stream_viewer_leave`, `stream_viewer_rejoin`, `stream_viewer_dismiss`, `stream_clear_notice`, (v0.6.0) `stream_audio_apps`.
TV (v0.6.0): `tv_info`, `tv_decide`, `tv_disconnect`.

O backend emite o evento `controllers-changed` com o estado completo dos slots sempre que algo muda, `peers-changed` com convites, pedidos pendentes e amigos confiáveis, `friend-status` com o andamento da conexão do amigo, `stream-changed` com os pares conectados e as transmissões enviada e recebida, e (v0.6.0) `tv-changed` com os pedidos e as TVs conectadas.

A janela tem uma permissão a mais desde a v0.4.0: `core:window:allow-set-fullscreen`, para o player abrir em tela cheia.

Além do `/ws` (celulares), o servidor local tem a rota `/peer`, usada só pelo app de um amigo na rede local, e (v0.6.0) a página `/tv` com o WebSocket `/tv/ws`, para a TV na mesma rede ([doc/tv.md](doc/tv.md)).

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

No **Prompt de Comando** (cmd), na raiz do projeto:

```bat
npm install
npm run tauri build
powershell -ExecutionPolicy Bypass -File scripts\package-release.ps1
```

No PowerShell, use `npm.cmd` no lugar de `npm` se o Windows bloquear scripts ("execução de scripts foi desabilitada").

O `npm run tauri build` gera os instaladores em `src-tauri/target/release/bundle/`. A primeira vez pode levar mais de 20 minutos. O script copia o instalador `.exe`, o `.msi` e a versão portátil para `release/v<versão>/` e gera o `SHA256SUMS.txt`. Para publicar, crie uma Release no GitHub com a tag da versão (por exemplo `v0.5.3`) e anexe os arquivos dessa pasta.

O script copia **só os instaladores da versão atual** (desde a v0.5.6; antes ele levava junto os de todas as versões que ainda estavam em `bundle\`) e apaga de `release\v<versão>\` instaladores de outras versões que tenham sobrado.

### Gerar o APK do Android (leve e assinado)

Pré-requisitos (uma vez): Android Studio com SDK, NDK e JDK (sem as variáveis `ANDROID_HOME`/`NDK_HOME`/`JAVA_HOME`, o Tauri e o script usam as pastas padrão do Android Studio) e os alvos do Rust:

```bat
rustup target add aarch64-linux-android armv7-linux-androideabi
```

No Prompt de Comando, na raiz do projeto:

```bat
powershell -ExecutionPolicy Bypass -File scripts\build-apk.ps1
```

- **Na primeira vez** o script pede uma senha e cria a chave de assinatura em `%USERPROFILE%\.android-keys\play-together-anywhere.jks` (fora do projeto) e o `src-tauri\gen\android\keystore.properties` (fora do Git). **Guarde a chave e a senha**: sem elas, a próxima versão não instala por cima da atual.
- Ele gera o APK de **release** (otimizado, sem símbolos de depuração), **um por arquitetura**, e copia para `release\v<versão>\android\`:
  - `Play-Together-Anywhere_<versão>_arm64-v8a.apk`: celulares e tablets atuais (é este que você manda para o tablet);
  - `Play-Together-Anywhere_<versão>_armeabi-v7a.apk`: aparelhos antigos de 32 bits;
  - `SHA256SUMS.txt`.
- Só 64 bits (mais rápido): `scripts\build-apk.ps1 -Targets aarch64`. Com emulador: `-Targets aarch64,armv7,x86_64`.
- Para publicar, anexe os arquivos de `release\v<versão>\android\` à mesma Release do GitHub dos instaladores do Windows.

A primeira compilação de release leva bastante tempo (mais de 20 minutos), porque o Rust otimiza o app inteiro junto com as dependências (`lto = true`) para cada arquitetura. As seguintes reaproveitam o que já foi compilado. Para testar no dia a dia, `npm run tauri android dev` é bem mais rápido. Detalhes, o APK de depuração e o iOS estão em [doc/mobile.md](doc/mobile.md#gerar-os-projetos-nativos-e-compilar).

Para uma versão nova, troque o número em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json`. O rodapé do app lê a versão do `package.json` no build, e o script de release, a do `tauri.conf.json`. A pasta `release/` fica fora do Git, porque binários não devem ser versionados.

### Testes do backend

```bash
cd src-tauri
cargo test
```

São 245 testes (v0.6.0): 244 rodam no `cargo test` comum e 1 (o de ponta a ponta da transmissão) só quando pedido. Os 31 novos da v0.6.0 cobrem o som por app, o empacotador fMP4, o AAC, a rota MSE e a segurança da TV (com o servidor de verdade). Os testes de cada versão estão descritos em [doc/historico.md](doc/historico.md) e [doc/testes.md](doc/testes.md). Os 84 da v0.3.0 cobrem:

- o convite de amigo: assinatura do Nick#ID (inclusive forjada e repetida), aprovação, recusa, amigo confiável, convite de uso único e sala cheia;
- a conexão **LAN Direta** ponta a ponta (descoberta por UDP, WebSocket, cartão e entrada no controle virtual) e a **Internet P2P** ponta a ponta com WebRTC real (dois pares no mesmo PC, sem STUN);
- o protocolo de 16 bytes, incluindo a compatibilidade com pacotes da v0.2.0;
- a conversão para o DualShock 4;
- o pareamento (token, código, retomada, prioridade do QR Code, sala cheia);
- a troca de slots e de modo, com o limite de frequência;
- testes de segurança do servidor: origem, credenciais, parâmetros inválidos, mensagens grandes ou inválidas, rotas desconhecidas, excesso de pacotes;
- testes ponta a ponta com WebSocket real, usando o backend simulado.

A conexão WebRTC por STUN real, atravessando roteadores diferentes, não é testada automaticamente: só dá para conferir com dois computadores em redes diferentes.

A v0.4 acrescenta 26 testes da transmissão em `src-tauri/src/stream/`:

- conversão BGRA → NV12 (cores BT.709, redução 2x, buffer curto), ritmo do áudio (silêncio, descarte, pausa longa) e Opus (codifica e decodifica um tom);
- sinalização: oferta de um par autorizado, resposta, recusa, SDP inválido ou grande demais, sessão desconhecida, segundo par ocupado, fim da sessão;
- sair e voltar: a oferta vale uma vez, sair mantém a transmissão disponível, voltar pede uma oferta nova que abre o player sozinha, pedido de volta a uma transmissão que acabou;
- vários amigos: qualidade da Internet quando um deles está pela Internet, cada amigo com os próprios slots, um sair sem afetar o outro;
- canal `input`: uma manete por slot, mensagens inválidas, amigo que já estava na sala;
- lista de janelas (o próprio app nunca aparece, ids inválidos são recusados);
- codificação H.264 real com o Media Foundation do Windows (GPU ou software).

Um teste de ponta a ponta captura a tela de verdade, codifica uma vez, transmite por WebRTC para **dois** receptores no mesmo PC, recebe uma manete de cada um e confere que, quando um sai, o outro continua recebendo. Ele precisa de uma sessão com monitor, então não roda no `cargo test` comum:

```bash
cargo test stream::tests::end_to_end -- --ignored --nocapture
```

### Teste do envio da manete pelo amigo

```bash
npm run test:friend
```

São 11 testes (Node 22.18 ou mais novo):
- 5 do `friendPacket.ts`: conversão da manete do navegador para o pacote de 16 bytes;
- 6 da v0.4.3 em `tests/friend-packet-043.test.mjs`: zona morta radial, gatilho em repouso, flag de manete física no pacote neutro e posições P1 a P4 estáveis.

### Testes do player de transmissão

```bash
npm run test:stream
```

São 7 testes do `streamMetrics.ts` (Node 22.18 ou mais novo): endereços de rede local, modo LAN / Internet / TURN, FPS e latência a partir do `getStats()`, codec e decodificação por hardware (v0.5.3), diagnóstico do gargalo do Remote Play (v0.5.8), Opus estéreo na resposta SDP e a mensagem de 17 bytes do canal `input`.

### Testes do app no celular (inclui o Remote Play)

```bash
npm run test:mobile
```

Deep Links, detecção de plataforma, controle virtual de toque e, desde a v0.5.3, as regras do Remote Play (`tests/remote-play.test.mjs`): perfis e o pedido de taxa no formato do PC, opacidade, ordem dos codecs, sequência dos pacotes, gesto da borda e cor do indicador.

### Testes da página do celular

```bash
npm run test:controller
```

Dois grupos de testes:

- **51 testes de unidade** da normalização de manetes (`gamepad-map.js`), direto no Node. Cobrem:
  - perfis, eixos, chapéu, zona morta, histerese e sanitização das entradas e do armazenamento;
  - a calibração: gatilhos em `buttons[]` e em `axes[]` com repouso 0, -1 e +1, Select e Start em índices altos, eixos de giroscópio que não param e botões presos;
  - o diagnóstico e a junção com o perfil automático.
- **39 testes no navegador**, num Chrome/Edge headless emulando um celular em paisagem com toque. Eles cobrem:
  - a ausência de flicker;
  - multitoque e D-Pad;
  - rótulos, ícones e cores;
  - pacotes enviados e manete física (perfis não padrão, Ace Pocket, calibração completa, limite de envio);
  - segurança: nome de manete malicioso, armazenamento adulterado, CSP e token removido da URL.

Precisam do Node 22+ e de Chrome, Edge ou Chromium instalado (ou da variável `CHROME_PATH`).

A lista completa está em [doc/testes.md](doc/testes.md).

### Editar a página do controle

A página do celular fica em `src-tauri/controller/` e é HTML, CSS e JavaScript puro, sem etapa de build. As cores vêm de `src/styles/tokens.css`, o mesmo arquivo do app do PC, servido em `/tokens.css`. Tudo isso é embutido no executável com `include_str!`, então qualquer mudança exige recompilar o Rust (o `npm run tauri dev` faz isso sozinho).

## Documentação técnica

Veja a pasta [`doc/`](doc/README.md): arquitetura, controles de celular, protocolo, identidade, temas, testes, Remote Play (v0.5.3) e histórico.

## Observações

- Os ícones em `src-tauri/icons/` (PC e iOS) e os do Android vêm de `src-tauri/icons/source/app-icon.png`. Para trocar, substitua a imagem e rode `npm run tauri icon src-tauri/icons/source/app-icon.png` (no Android, veja o passo extra em [doc/mobile.md](doc/mobile.md)).
- Se você apagar o item `org.playtogetheranywhere.app` do cofre do sistema, uma nova identidade será criada na próxima abertura. A anterior não pode ser recuperada.
- O projeto ViGEmBus foi arquivado pelo autor, mas o instalador continua disponível e funcional no Windows 10 e 11.

## Autor

Criado e mantido por **Juliano Ferreira Rodrigues**. A assinatura e a versão aparecem no rodapé do app (`src/components/AppFooter.vue`).

## Licença

© Juliano Ferreira Rodrigues. MIT (informada em `package.json` e `Cargo.toml`). Adicione um arquivo `LICENSE` antes de publicar.
