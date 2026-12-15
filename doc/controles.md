# Controles de celular

Implementação: `src-tauri/src/controllers.rs` (Hub), `src-tauri/src/gamepad.rs` (controle virtual), `src-tauri/src/server.rs` (rede) e `src-tauri/controller/` (página do celular).

Para o guia de uso, veja o [README da raiz](../README.md).

## Papéis

| Peça | Responsabilidade |
| --- | --- |
| `controller/` | Desenha o controle no celular, lê toque e manete física, envia pacotes |
| `server.rs` | Serve a página, abre o WebSocket, valida `Origin`, limites e tempo de silêncio |
| `Hub` | Decide quem entra, em qual slot, e repassa a entrada ao controle virtual |
| `gamepad.rs` | Cria e destrói controles virtuais Xbox 360 ou DualShock 4, e converte o estado para o DS4 |
| Frontend Vue | Mostra o QR Code e os slots; envia mover e desconectar |

## Slots

- Quatro slots fixos (P1 a P4). Cada slot ocupado tem um controle virtual próprio.
- O controle virtual pertence ao **slot**, não ao celular. Ao trocar dois celulares de slot, cada controle virtual continua no mesmo lugar. O Hub só reatribui os aparelhos e envia estado neutro ao controle virtual para o jogo não herdar botões pressionados.
- O controle virtual é criado quando o celular entra e removido quando ele sai. Ao remover, o estado é zerado e o dispositivo é desligado.
- Se o backend falhar ao criar o controle (por exemplo, sem ViGEmBus), o celular continua conectado. O erro aparece no cartão do slot (`padError`) e em um aviso no celular.

## Amigos pelo Nick#ID (v0.3.0)

Um amigo que entra pelo app dele (convite, veja [protocolo.md](protocolo.md#convite-de-amigo-v030)) usa o mesmo `Hub` dos celulares, com estas diferenças:

| Item | Celular (QR Code / código) | Amigo |
| --- | --- | --- |
| Credencial no Hub | `Token`, `Pin` ou `Resume` | `Credential::Approved`, só depois de `peers.rs` conferir a assinatura e a aprovação do dono |
| `PairMethod` | `Qr` ou `Code` | `Friend` (aparece como "Amigo (Nick#ID)") |
| `LinkKind` | sempre `Lan` | `Lan` (LAN Direta) ou `Internet` (Internet P2P). O painel Jogadores mostra o indicador |
| Slot | `Qr` do menor para o maior, `Code` do maior para o menor | Do menor livre, como o QR Code |
| Prioridade | QR substitui o último `Code` se a sala estiver cheia | Não substitui ninguém. Com a sala cheia, o amigo recebe o erro `full` |
| Retomada | Chave de retomada guardada na aba | Nenhuma: reconecta pelo Nick#ID assinado (amigo confiável) ou com novo convite |
| `client_id` | Sorteado pelo celular | `peer-` + 32 primeiros caracteres da chave pública. A mesma pessoa conectando de novo substitui a conexão antiga e mantém o slot |
| Nome no painel | Nome digitado | `Nick#0000` |
| Modo XInput / D-Input | Pedido na URL e no bit do pacote | Entra em XInput e pode pedir D-Input pelo bit do pacote, com o mesmo limite de 1 troca por segundo |

A sessão de entrada é a mesma função que atende os celulares (`server::serve_joined`): `welcome`, repasse de `slot`, `mode` e `kicked`, limite de 120 pacotes por segundo, 5 s de silêncio e 50 pacotes inválidos. O app do amigo reenvia o último estado a cada segundo para não ser desconectado por silêncio.

Segurança do convite:

- **Nada de slot antes da decisão.** O amigo só entra no `Hub` depois de **Aceitar** (ou se estiver em `trust.json`).
- **Pendentes:** até 8, um por chave e um por convite. Até 16 diálogos de identificação ao mesmo tempo, cada um com 10 s.
- **Convite:** 128 bits, 10 minutos, uso único (consumido ao aceitar). Recusar não o consome.
- A origem de navegador é recusada em `/peer`.

## Pareamento

A janela do QR Code chama `pairing_start`, que gera um par **token + código de 6 dígitos**. Gerar de novo invalida o par anterior.

| Item | Regra |
| --- | --- |
| Token | 128 bits de `OsRng`, comparado em tempo constante |
| Código | 6 dígitos. Depois de 5 erros seguidos, o código é trocado |
| Validade | 10 minutos (`PAIRING_TTL`) |
| Fim do pareamento | Fechar a janela ou expirar chama `pairing_stop`. Sem pareamento ativo, token e código são recusados |
| Rede escolhida | O parâmetro `host` só vale se for um IP privado desta máquina. Caso contrário, usa o primeiro da lista |

Quem já entrou não é afetado quando o pareamento termina.

## Prioridade do QR Code

| Entrou por | Slot escolhido |
| --- | --- |
| QR Code | Menor slot livre (P1 primeiro) |
| Código | Maior slot livre (P4 primeiro) |
| Retomada | O slot em que estava, se ainda estiver livre; senão, pela regra do método original |

Com os 4 slots cheios, um celular que entra por QR Code expulsa o **último** que entrou por código (maior `joined_seq`). Se não houver ninguém entrado por código, recebe "Sala cheia".

## Retomada de conexão

- Ao entrar, o celular recebe uma chave de 128 bits e a guarda em `sessionStorage` (vale para a aba).
- A chave fica ligada ao `cid` (identificador do aparelho, guardado em `localStorage`). Outro aparelho com a mesma chave é recusado.
- Reconectar com a chave devolve o mesmo slot, mesmo depois de o pareamento ter expirado.
- Se a chave for recusada, a página tenta o token ou o código que ainda tiver. Sem nenhum, mostra a tela de código.
- A chave é revogada quando o PC desconecta o celular. A chave nova é emitida a cada entrada.
- As chaves ficam só em memória e não têm prazo. Fechar o app apaga todas.

## Modo controle direto no app (v0.5.6)

O app do celular pode entrar no hub como a página do navegador: lendo o QR Code do **Conectar Controle Celular**, sem identidade, convite ou sala de amigo (`src-tauri/src/pad_link.rs`, `src/components/mobile/DirectController.vue`). Para o PC, o aparelho é um celular pareado por QR Code (`PairMethod::Qr`): mesma prioridade de slot, mesmo limite de sala, mesmo **Desconectar**.

| Item | Regra |
| --- | --- |
| QR Code aceito | Só o formato do PC: `http://<IPv4>:<porta>/?t=<token hex>` (`parse_pairing_url`). Convite `pta1:` ou outro texto recebe uma mensagem dizendo qual botão usar (`padLinkQr.ts`) |
| Endereço | Só rede local: IPs privados, link-local, `100.64.0.0/10` (VPN/CGNAT) e o próprio aparelho. Um QR Code que aponte para a Internet é recusado |
| Conexão | WebSocket do Rust para `/ws?cid=app-…&name=…&mode=…&t=…`, sem `Origin` (cliente que não é navegador) e com o Nagle desligado (`connect_async_with_config(.., true)`) |
| Envio | O último pacote a cada mudança e a cada 1 s (o servidor derruba quem fica 5 s mudo). O pacote neutro inicial já leva o bit do modo pedido |
| Retomada | Depois do `welcome`, quedas de rede reconectam sozinhas com a chave de retomada (até 5 tentativas, 800 ms entre elas), no mesmo slot. `kicked` (desconectado no PC) encerra sem reconectar |
| Manete física | A manete lida pelo código nativo vai do Rust direto para esta conexão e tem prioridade sobre o toque, como na sala de um amigo |
| XInput cheio | Os avisos `mode`/`reason` do PC mudam o layout do app para D-Input, como na sala de um amigo (`forcedDinput`) |
| Segundo plano | Conectado, abre a mesma sessão de controle (Foreground Service, tela bloqueada). A sessão só fecha quando nem a sala do amigo nem o modo direto precisam dela (`holdControllerSession`) |

## Mesmo aparelho, duas conexões

Se o mesmo `cid` entra de novo (outra aba, reconexão rápida), a conexão antiga recebe `kicked` e a nova ocupa o mesmo slot. O fechamento tardio da conexão antiga é ignorado e não derruba a nova.

## Mover e desconectar (PC)

- `controller_move(id, slot)`: se o slot de destino estiver ocupado, os dois aparelhos trocam. Cada celular afetado recebe `{"type":"slot","slot":N}`. As chaves de retomada são atualizadas para o slot novo.
- `controller_disconnect(id)`: o celular recebe `kicked` ("Desconectado pelo PC.") e a chave de retomada é revogada.

## Repasse para a transmissão (v0.5.4)

Quando este aparelho **assiste** a uma transmissão (player aberto e não minimizado), os celulares pareados nele pela página do controle (QR Code ou código) jogam no PC que transmite:

- `Hub::set_relay` tira o controle virtual local desses slots (o painel **Jogadores** mostra **📺 Na transmissão**) e manda cada pacote, já validado, para o player pelo evento `relay-input`. O player envia pelo canal `input` como manete 4 a 7.
- Trocar XInput/D-Input continua funcionando: o modo fica guardado e o PC que transmite troca o controle virtual de lá.
- Mover ou desconectar um celular repassado manda um pacote neutro para a posição antiga dele do outro lado, no modo dele (XInput/D-Input), para não trocar o tipo do controle de lá. Mover um amigo não manda nada (criaria um jogador fantasma no PC que transmite). Desligar o repasse (minimizar, sair, cair) também solta tudo, e os controles virtuais locais voltam.
- **Nunca são repassados:** amigos que entraram por Nick#ID e manetes que chegaram por uma transmissão para este aparelho. Assim não há laços (A assiste B, que assiste A) e ninguém de fora usa este aparelho como ponte para mandar comandos ao PC de um terceiro.

## Origem da entrada

O bit 0 de `flags` indica manete física. O Hub registra isso como `source` (`touch` ou `gamepad`) e o painel mostra o selo correspondente.

## Modo XInput / D-Input (v0.2.1)

Cada celular escolhe o tipo de controle virtual do seu slot:

| Modo | Controle virtual | Layout na tela |
| --- | --- | --- |
| `xinput` (padrão) | Xbox 360 com fio | A B X Y, LB/RB, LT/RT, Select/Start, Xbox |
| `dinput` | DualShock 4 com fio | ✕ ○ □ △ (SVG), L1/R1, L2/R2, Select/Start, Home; destaques azuis no lugar do verde |

- **Entrada:** o modo vem no parâmetro `mode` da URL. O Hub cria direto o controle do tipo certo.
- **Troca:** o bit `FLAG_DINPUT` de cada pacote. Quando ele difere do modo atual, o Hub:
  1. envia estado neutro ao controle antigo e o remove;
  2. cria o do novo tipo no mesmo slot;
  3. responde `{"type":"mode","mode":...,"padError":...}`.
- **Limite:** uma troca por segundo por celular (`MODE_SWITCH_COOLDOWN`). Pedidos dentro do intervalo ficam pendentes e são aplicados no pacote seguinte depois dele. O sinal de vida de 1 s garante que esse pacote chegue.
- **Troca de slots:** o modo pertence ao celular. Se o novo ocupante de um slot usa outro modo, o slot troca o tipo do controle.
- O estado no Hub é sempre no layout do XInput. `gamepad::to_ds4` faz a conversão no envio ao DS4 (tabela em [protocolo.md](protocolo.md#conversão-para-o-dualshock-4-modo-d-input)).
- `xinputIndex` só existe no modo XInput. O DS4 não tem índice XInput.
- (v0.5.5) Com as 4 posições do XInput ocupadas, um slot em modo XInput recebe um DS4. Veja [Limite de 4 controles XInput](#limite-de-4-controles-xinput-v055).

## Manete física: normalização (v0.2.1)

Arquivo: `src-tauri/controller/gamepad-map.js` (global `PtaGamepad`). É um módulo puro, sem DOM, rede ou armazenamento, testado direto no Node por `tests/gamepad-map.test.mjs`.

### Camada única

```
 Toque na tela ──► applyTouch() ─┐
                                 ├─► estado lógico ──► commit() ──► pacote de 16 bytes
 Gamepad API ──► leitor do perfil┘    { buttons: {A, B, …, DPAD_*},
   (gamepad-map.js)                     LT, RT (0..1), LX, LY, RX, RY (-1..1, Y+ = cima) }
```

- Os nomes do estado lógico são as chaves de `BTN` e os `data-btn` da tela. Toque e manete passam pela mesma função `commit`, que é o único lugar que converte para o protocolo. Isso vale nos dois modos: o PC faz a conversão para o DS4 depois.
- A tela segue o padrão W3C, em que a **posição** física manda: o botão de baixo é A/✕, o da direita B/○, o da esquerda X/□ e o de cima Y/△.

### Por que perfis

Muitos controles Bluetooth não seguem o layout W3C:

- No Chrome do Android, `mapping` vem `"standard"` mesmo quando os índices estão errados. Isso está registrado para o DualShock 4 ([issue 40110064](https://issues.chromium.org/issues/40110064)). Por isso um perfil pode valer qualquer que seja o `mapping`.
- Controles com botões no estilo Switch (A à direita, B embaixo), como o AceGamer Pocket Controller no modo N-S, costumam enviar pelo **nome** do botão e não pela posição. O resultado é A↔B e X↔Y trocados em relação à tela.
- Controles DirectInput e HID genéricos usam outra ordem de botões e mandam D-Pad e gatilhos como eixos.

### Escolha do perfil (`chooseProfile`)

1. Escolha salva para este `gamepad.id` (perfil embutido ou calibração).
2. Perfil embutido cujo padrão de nome bate com o `gamepad.id`.
3. `mapping === "standard"`: perfil **Padrão**.
4. Senão, um genérico pelo número de botões: 15 ou mais dá **HID genérico**; menos dá **DirectInput genérico**.

### Perfis embutidos

| id | Nome | Detecção automática | Diferenças em relação ao padrão |
| --- | --- | --- | --- |
| `standard` | Padrão (W3C) | `mapping === "standard"` | Nenhuma. Gatilhos nos botões 6 e 7, D-Pad 12 a 15, Home 16 |
| `switch-layout` | Layout Switch / Ace Pocket | Nome contém "AceGamer", "Ace Pocket" ou "Pocket Ace" | A↔B (botões 1/0) e X↔Y (3/2) |
| `android-hid` | HID genérico (Android/Linux) | Não padrão com 15 ou mais botões | Ordem Linux/Android: A 0, B 1, X 3, Y 4, L1 6, R1 7, L2 8, R2 9, Select 10, Start 11, Home 12, L3 13, R3 14; D-Pad nos eixos 6/7 |
| `dinput` | DirectInput genérico | Não padrão com menos de 15 botões | □ 0, ✕ 1, ○ 2, △ 3, L1 4, R1 5, L2 6, R2 7, Select 8, Start 9, L3 10, R3 11, Home 12; D-Pad no chapéu do eixo 9; analógico direito nos eixos 2/5 |

O perfil da Ace Pocket e os genéricos seguem layouts comuns, mas **não foram confirmados num aparelho real**. O nome exato que o AceGamer anuncia no Bluetooth também não foi confirmado. Para qualquer controle que ainda saia trocado, a resposta é a calibração.

### Formato de um perfil

```js
{ id, name,
  buttons:  { A: [vínculo, …], …, DPAD_RIGHT: [...] },   // até 3 vínculos por botão (vale o maior)
  triggers: { LT: [...], RT: [...] },
  sticks:   { LX: { a: 0, inv: false }, LY: { a: 1, inv: true }, … } }
```

| Vínculo | Lê | Uso |
| --- | --- | --- |
| `{ b: i }` | `buttons[i].value` (ou 1 se `pressed`) | Botões e gatilhos analógicos |
| `{ a: i, dir: 1\|-1, rest: 0\|-1 }` | Metade de um eixo, normalizada a partir do repouso | D-Pad e botões em eixo (`rest: 0`), gatilhos em eixo (`rest: -1`) |
| `{ hat: i, dir: "up"\|"down"\|"left"\|"right" }` | Chapéu (POV) num único eixo: -1 é cima, de 2/7 em 2/7 no sentido horário; fora de [-1, 1] é solto | D-Pad de controles DirectInput |

### Leitura sem disparo fantasma

| Medida | Valor |
| --- | --- |
| Botão (ou eixo usado como botão) aperta / solta | ≥ 0,5 / < 0,3 (histerese, sem "tremor"). Um botão com `pressed === true` conta como apertado mesmo com valor baixo |
| Zona morta radial dos analógicos | 0,12, com reescala para 0–1 |
| Zona morta dos gatilhos | 0,05 |
| Eixo de gatilho só conta depois de ser visto em repouso | O Chrome reporta 0 (meio curso, se o repouso é -1) até o primeiro movimento. Sem esta regra, o gatilho apertaria sozinho pela metade. A mesma regra impede que um eixo de gatilho usado por engano como D-Pad fique sempre apertado |

### Calibração

Dois botões no painel "Manete conectada":

- **Calibrar / Remapear**: 21 passos, um por controle da tela, no layout atual. São ✕ ○ □ △ (ou A B X Y), L1/R1, L2/R2, Select, Start, Home, L3, R3, as 4 direções do D-Pad e as 2 direções de cada analógico.
- **Calibrar só L2/R2 (ZL/ZR)**: só os 2 passos dos gatilhos traseiros.

Fluxo:

1. **Medição do repouso** (`createBaseline`, cerca de 0,5 s, "não toque na manete"). Ela lê **todos** os botões (valor, `pressed`, `touched`) e **todos** os eixos que o navegador expõe, até os índices 31, e produz:
   - o repouso de cada eixo (média), ponto de partida do **zero dinâmico** (abaixo);
   - os **eixos-sensor**: eixos que variam sozinhos (amplitude acima de 0,1), como o giroscópio e o acelerômetro que controles como a AceGamer expõem como eixos extras. Ficam fora da captura;
   - os **botões presos**: ativos em repouso, ignorados até serem soltos uma vez.
2. Em cada passo, a captura (`createCapture`) passa por três fases:
   - **Esperando soltar**: tudo precisa estar em repouso antes de ouvir.
   - **Ouvindo**: qualquer botão ou eixo ativo inicia o aperto.
   - **Segurando**: acompanha todos os botões e eixos. Quando tudo é **solto**, escolhe o controle, e a tela mostra "Agora solte." enquanto isso.
3. Um controle já usado em outro passo é recusado, com aviso. **Pular** mantém o que o perfil em uso já fazia para aquele controle.
4. Durante a calibração, o celular envia estado neutro ao PC.
5. No fim, `mergeProfile` junta o que foi calibrado ao perfil que estava em uso (veja "Junção com o perfil automático"), e o resultado é salvo como "Calibração salva" para este `gamepad.id`. **Cancelar** descarta tudo.

#### O que conta como acionado

| Origem | Ativo (inicia o aperto e aparece no diagnóstico) | Vira vínculo, ao soltar | Vínculo salvo |
| --- | --- | --- | --- |
| `buttons[i]`, qualquer índice de 0 a 31 | `pressed`, `touched` ou `value > 0,15` | Sempre. Se vários acenderam, vale o de maior valor | `{ b: i }`. Na leitura, o gatilho usa o `value` analógico (ou 1, se vier só `pressed`) |
| `axes[j]` (não chapéu, não sensor) | Variação acima de 0,15 em relação ao **repouso atual** | O eixo que **mais se moveu**, se passou de 0,4 (0,5 nos passos de analógico) | `{ a: j, dir, rest }`, calculado na soltura (abaixo) |
| `axes[j]` com chapéu em repouso (> 1,05) | Qualquer direção | Uma das 4 direções retas (diagonal não vale) | `{ hat: j, dir }` |

- **Botão tem preferência sobre eixo.** Se o mesmo gatilho vier em `buttons[]` e em `axes[]` (alguns controles fazem isso), vale o botão, por ser mais confiável.
- **Por que 0,15 para detectar e 0,4 para aceitar um eixo.** O 0,15 garante que nada passe despercebido: Select, Start, Home, gatilhos e botões extras em índices altos. Já um toque de leve num analógico (0,2–0,3) durante o passo "Select" não pode virar o Select. Nesse caso a tela mostra "Movimento pequeno demais. Aperte até o fim e solte." e o passo continua.
- **Sem travar.** Antes, um único eixo que nunca parava (um sensor) ou um botão ativo em repouso deixava a calibração inteira esperando "tudo solto" para sempre. Nada era reconhecido, nem Select, Start ou gatilhos. Agora os sensores e os botões presos detectados na medição ficam de fora. Um eixo que muda em mais da metade das leituras e impede o repouso por cerca de 2 s (ou o fim de um aperto por cerca de 5 s) passa a ser tratado como sensor.

#### Gatilhos traseiros (L2/R2 / ZL/ZR / LT/RT) em eixos: zero dinâmico

Gatilhos em eixo variam muito de controle para controle:

| Caso | Repouso | Apertado |
| --- | --- | --- |
| Gatilho "cheio" | -1 | +1 |
| Gatilho invertido | +1 | -1 |
| Meio eixo | 0 | +1 (ou -1) |
| Chrome antes do 1º movimento | Reporta **0**, mesmo que o repouso real seja -1 ou +1 | O valor real |

Por isso o repouso não é fixo:

- **O repouso vem da soltura.** Ao soltar, a captura espera o eixo parar (4 leituras seguidas com variação abaixo de 0,05) e usa esse valor como repouso. O pico só avança no sentido do primeiro movimento: um gatilho que estava no 0 do Chrome, foi a 0,9 e parou em -1 não troca o pico pela soltura. Com o repouso e o pico, calcula:
  - `dir` = sinal de (pico − soltura);
  - `rest` = -1 se `dir × soltura ≤ -0,5` (gatilho de -1 a 1 ou de 1 a -1), senão 0 (meio eixo).
  Exemplos: de -1 a 1 dá `{ dir: 1, rest: -1 }`; de 1 a -1 dá `{ dir: -1, rest: -1 }`; de 0 a 1 dá `{ dir: 1, rest: 0 }`; começando no 0 do Chrome e soltando em -1 dá `{ dir: 1, rest: -1 }`.
- **Eixo que "acorda" sozinho vira repouso.** Enquanto espera tudo ser solto, um eixo parado fora do repouso por ~250 ms (15 leituras) é adotado como novo repouso. Um gatilho que passou de 0 para -1 não é confundido com um aperto.
- **O repouso aprendido vale para os passos seguintes**, então o R2 depois do L2 não sofre com o eixo do L2.

Na leitura, `{ a, dir, rest: -1 }` vira `(dir × valor + 1) / 2`: 0 solto, 0,5 no meio, 1 no fundo. O eixo só passa a contar depois de ser visto em repouso, o que evita o meio curso fantasma do 0 do Chrome.

#### Diagnóstico ao vivo

No painel "Manete conectada" e na tela de calibração, a linha **Diagnóstico** mostra os índices crus que o navegador entrega naquele instante (`describeActivity`, atualizado a cada 100 ms):

```
22 botões, 14 eixos · Botões: b8 b21 · Eixos: a6=+1.00 · Sensores ignorados: a8 a9 a10 a11 a12 a13
```

- `bN`: botão ativo. `bN=0.42` aparece com o valor, quando parcial; `bN(toque)` aparece quando só o `touched` está ligado.
- `aN=±v`: eixo fora do repouso. O chapéu aparece quando aponta.
- **Sensores ignorados**: eixos que variam sozinhos.
- **Outra manete [N] …**: aparece quando o navegador vê mais de um dispositivo. Alguns controles Bluetooth se apresentam como dois dispositivos, e Select, Start ou Home podem chegar pelo segundo. O app lê os controles só da primeira manete. Se um botão aparecer ali, isso mostra que ele chega por outro dispositivo.

O repouso do diagnóstico é medido por cerca de 0,5 s quando a manete aparece. Até lá, a linha mostra "medindo repouso…".

**Se um botão não aparece no diagnóstico, ele não está chegando ao navegador.** Nenhum mapeamento resolve nesse caso. Causas conhecidas no Android:

- o sistema usa o botão (por exemplo, Select enviado como "Voltar", ou Home);
- o Chrome descarta botões desconhecidos ([issue 585622132](https://issues.chromium.org/issues/585622132/resources): `KEYCODE_BUTTON_C`/`Z`).

O que fazer: trocar o modo da manete (X-Input ↔ N-S), testar outro navegador ou atualizar o Chrome.

#### Junção com o perfil automático (`mergeProfile`)

- O que foi calibrado substitui; o que foi pulado continua como estava no perfil em uso. "Calibrar só L2/R2" mantém todos os outros botões.
- Para não haver disparo duplo nem fantasma, sai do perfil antigo:
  - a mesma entrada usada por outro controle (por exemplo, L2 calibrado no botão 4 tira o L1 do botão 4);
  - o uso de um eixo capturado com outra natureza. Um eixo que virou gatilho deixa de ser lido como analógico ou D-Pad. Exemplo: L2 no eixo 3, que o perfil padrão lia como analógico direito vertical.
- Pares legítimos ficam: calibrar D-Pad ← num eixo mantém o → do mesmo eixo, e uma direção do chapéu mantém as outras.

O painel também mostra ao vivo quais botões da tela estão sendo acionados ("Apertado agora: …"), para conferir o mapeamento sem abrir o jogo.

### Armazenamento

- Chave `pta.gamepads` no `localStorage`: lista de `[gamepad.id, { selected, custom? }]`.
- `selected` é o id de um perfil embutido, `"custom"` (usa a calibração) ou `"auto"` (detecção automática, com a calibração guardada para voltar a ela).
- Guarda no máximo 8 manetes (as mais recentes) e no máximo 16 KB de JSON.

### Segurança

| Ameaça | Proteção |
| --- | --- |
| Valores estranhos da Gamepad API (NaN, Infinity, texto, listas curtas ou nulas) | Só números finitos contam; botões em [0, 1], eixos em [-2, 2]; índice fora da lista vale 0 |
| Índices inválidos no perfil | Botões 0 a 31, eixos 0 a 31, só inteiros; até 3 vínculos por controle. A leitura (`snapshot`) também para em 32 botões e 32 eixos, mesmo que o navegador exponha mais |
| Texto no diagnóstico | Só números e índices gerados pelo app; o nome de outra manete passa por `sanitizeId`; tudo com `textContent`, atualizado no máximo a cada 100 ms e só quando muda |
| `localStorage` adulterado (por outra página na mesma origem ou pelo usuário) | `parseSaved` descarta tudo fora do formato. Usa `Map`, então `__proto__` não altera objetos. Ids de perfil só são aceitos se forem próprios de `BUILTIN_BY_ID` (nada de `toString`). Limite de tamanho e de quantidade |
| Nome malicioso da manete (`gamepad.id`) | Sem caracteres de controle, até 128 caracteres, exibido só com `textContent` |
| Perfis embutidos alterados em tempo de execução | Congelados (`Object.freeze` profundo) |
| Flooding de eventos na rede | Zona morta corta o ruído do analógico parado. O celular envia no máximo 1 pacote a cada 16 ms. O PC aplica no máximo 120 por segundo por conexão (veja [protocolo.md](protocolo.md#regras)) |

## Botão Home (v0.2.1)

- Bit `0x0400` do pacote. Vai ao Xbox 360 como Guide e ao DS4 como PS (`special = 0x01`).
- Na tela, fica entre Select e Start. Na manete física, é o botão 16 do mapeamento `standard`.
- A Steam abre o overlay com esse botão. No Windows, o Guide também pode abrir a Xbox Game Bar. No Android, o sistema pode capturar o botão do meio de uma manete física antes de chegar ao navegador.

## Controle virtual por sistema

| Sistema | Backend | Observação |
| --- | --- | --- |
| Windows | `VigemBackend` (crate `vigem-client`, recurso `unstable_ds4`) | Xbox 360 ou DualShock 4 com fio. Exige o driver ViGEmBus |
| Linux, macOS | `MockBackend` | Guarda o último estado, sem dispositivo real. O painel mostra "Modo de desenvolvimento" |

- No Windows, a conexão com o driver é feita na primeira criação de controle e reutilizada. Se o driver não existir, a próxima criação tenta de novo, então instalar o driver com o app aberto funciona.
- O índice XInput (`xinputIndex`) vem do driver e pode diferir de P1 a P4.

### Limite de 4 controles XInput (v0.5.5)

O Windows tem 4 posições XInput para o sistema inteiro. Manetes físicas, os controles virtuais deste app e os de outros programas (Steam, DS4Windows) dividem essas 4 posições. Um Xbox 360 virtual criado sem posição existe, mas jogos XInput não o enxergam.

| Situação no PC, conferida **antes** de criar o Xbox 360 | O que o slot recebe |
| --- | --- |
| Alguma das 4 posições XInput está livre | Xbox 360, como antes |
| As 4 posições ocupadas (`PadBackend::xinput_full`, que chama `XInputGetState` de 0 a 3), mas o Xbox 360 criado ganhou posição (outra acabou de liberar) | Xbox 360, como antes |
| As 4 posições ocupadas e o Xbox 360 criado ficou sem posição | DualShock 4 virtual, com o aviso `padNote` no card do jogador. O Xbox 360 invisível é desconectado |

- A conferência é feita antes de criar o controle. Depois, as 4 posições ocupadas incluiriam o próprio controle novo, e num ViGEmBus antigo que não informa a posição (`xinput_index` sempre vazio) o 4º controle, visível para o jogo, viraria DS4 por engano.
- Com o XInput cheio antes, `Hub::xinput_index_of` consulta a posição de novo até `XINPUT_INDEX_RETRIES` (5) vezes, a cada 20 ms. Sem o XInput cheio, não há espera.
- Com o DS4 no slot, o `mode` do aparelho **passa a ser `dinput`** (`Device::settle_mode`) e `forced_dinput` fica ligado. O painel mostra "D-Input (PS4)" e o aviso `padNote`.

#### Abertura direta em D-Input no aparelho (v0.5.5)

O aparelho é avisado e abre o controle já no layout D-Input (✕ ○ □ △, L1/L2/R1/R2), na página web e no app:

| Momento | Mensagem do PC | O que o aparelho faz |
| --- | --- | --- |
| Entrada com o XInput cheio | `welcome` com `mode: "dinput"` e `reason: "xinputFull"` | Abre direto em D-Input e mostra o aviso. Nada é gravado como preferência |
| XInput fica cheio numa troca de slot, de modo ou no fim do repasse | `mode` com `mode: "dinput"` e `reason: "xinputFull"` | Troca para D-Input na hora |
| O usuário troca para XInput à mão com o XInput ainda cheio | `mode` com `reason: "xinputFull"` de novo (no máximo 1 por segundo) | Volta ao D-Input. O DS4 nunca é recriado |
| Abre vaga e o aparelho pede XInput (troca de modo, de slot ou reconexão) | `mode` com `mode: "xinput"` e `reason: "xinputRestored"` | Volta ao XInput |

- **Preferência do usuário:** continua a que ele escolheu (`pta.mode` na página web, `pta.padLayout` no app). A página web envia a preferência na URL ao reconectar (`preferred` em `controller.js`); o app guarda a preferência separada do layout em uso (`usePadLayout.ts`, `applyHostLayout`). Ao sair da sala, o app volta à preferência.
- **App:** `friend.rs` lê `reason` do `welcome` e do `mode` e publica `forcedDinput` e `modeNotice` no status da sala. `useFriend.ts` aplica no layout, que vale para a tela de controle, o Remote Play e a manete física nativa (`native_pad_layout`).
- **Clientes que não entendem o aviso** (PC amigo pela Gamepad API, player de transmissão, versões antigas) continuam mandando pacotes XInput. O hub mantém o DS4 sem recriar e sem repetir o aviso: ele só é repetido para quem já mandou pacotes em D-Input depois do aviso (`forced_ack`).
- **Repasse (celular pareado num aparelho que assiste):** enquanto repassado, o D-Input forçado sai (o XInput deste PC não importa) e o aparelho recebe `xinputRestored`. Quando o repasse termina, a regra vale de novo.
- Uma troca de modo ou de slot com o XInput ainda cheio mantém o DS4 que já está no slot (`ensure_pad`), em vez de desconectar e reconectar (o jogo veria o controle sumir).
- Jogos só XInput continuam limitados a 4 controles. O DS4 funciona em jogos com suporte a PlayStation (DirectInput, SDL, Steam Input).
- `XboxPad` e `Ds4Pad` implementam `Send` manualmente (`unsafe`). Os handles do Windows podem trocar de thread, e todo acesso passa pelo mutex do Hub.
- O `MockBackend` registra o tipo de cada controle criado e se ele ainda está plugado. É isso que os testes de troca de modo verificam.

## Página do celular

- HTML, CSS e JavaScript puros, sem build.
- Toque: pointer events com suporte a vários dedos. Arrastar o dedo entre botões troca o botão pressionado. Com o dedo fora de qualquer controle (vão, canto arredondado), o botão continua pressionado até o dedo sair da tela ou entrar em outro controle. Antes ele soltava, e isso causava o flicker. O DOM só muda quando o estado muda (`setDown`). Analógicos têm zona morta de 8%.
- D-Pad com 8 setores (diagonais).
- Manete física: lida pela Gamepad API e normalizada por perfil (veja "Manete física: normalização"). Ao detectar uma, os botões da tela somem e aparece o painel com perfil, conferência ao vivo e calibração. Ao perder, voltam.
- Envia um pacote a cada mudança (no máximo um por quadro) e um a cada segundo como sinal de vida.
- Ao ir para segundo plano, solta todos os botões e envia estado neutro.
- Reconexão automática com espera crescente de 1 s até 8 s.
- Vibração (se disponível), tela cheia, trava de orientação e bloqueio de suspensão da tela (só em HTTPS, então normalmente indisponível).
- Barra do topo (v0.2.1): slot, origem (toque/manete), **modo** (XInput/D-Input), **tema** (Escuro/Claro), vibração e tela cheia. Modo e tema ficam em `localStorage` (`pta.mode`, `pta.theme`). Só valores conhecidos são aceitos; qualquer outro volta ao padrão.
- Os textos de cada layout ficam no HTML, em `.for-xbox` e `.for-ps`, e o CSS mostra os do `data-layout` ativo. O JavaScript não monta nenhum texto de botão. Os símbolos do PlayStation são SVG na mesma caixa, centrados, com o ✕ como referência de tamanho. As cores vêm de `/tokens.css` (veja [temas.md](temas.md#página-do-celular-v021)).

## Segurança

| Medida | Onde |
| --- | --- |
| Credencial obrigatória para o WebSocket | `controllers.rs` / `server.rs` |
| Comparação em tempo constante de token, código e chave | `ct_eq` |
| Verificação de `Origin` (recusa outros sites com 403) | `same_origin` |
| Mensagens acima de 1024 bytes recusadas | `MAX_WS_MESSAGE` |
| Conexão sem tráfego por 5 s é encerrada e o slot liberado | `IDLE_TIMEOUT` |
| Mais de 50 pacotes inválidos derrubam a conexão | `MAX_BAD_PACKETS` |
| No máximo 120 pacotes aplicados por segundo por conexão; o mais recente acima do limite é guardado e aplicado depois | `PacketLimiter`, `MAX_PACKETS_PER_WINDOW` |
| `cid` restrito a letras, números, `-` e `_` (até 64) | `valid_client_id` |
| Nome sem caracteres de controle, até 24 caracteres | `sanitize_name` |
| CSP restritiva e `Referrer-Policy: no-referrer` na página | `index()` em `server.rs` |
| Token removido da barra de endereço ao abrir | `controller.js` |
| Cabeçalho `Host` só entra na CSP se tiver formato seguro | `safe_host` |
| `mode` só aceita `xinput` ou `dinput` (400 nos demais) | `ws_upgrade` / `PadKind::from_query` |
| No máximo 1 troca de modo por segundo por celular | `MODE_SWITCH_COOLDOWN` |
| Flags desconhecidas zeradas na decodificação | `FLAGS_VALID` |
| Estado neutro antes de remover qualquer controle virtual | `ensure_pad`, `Drop` de `XboxPad`/`Ds4Pad` |
| Só rotas fixas; nenhum arquivo do disco é servido | `router` (tudo embutido com `include_str!`) |

Limitações conhecidas:

- O tráfego não é criptografado. Qualquer dispositivo na mesma rede que veja o QR Code ou o código pode entrar enquanto o pareamento estiver ativo.
- O servidor escuta em todas as interfaces, não só na rede privada. O firewall do Windows pergunta pelo perfil de rede na primeira execução.
- Não há limite de tentativas de código por IP, só por pareamento (5 erros trocam o código).
- A verificação de `Origin` protege contra páginas de outros sites, mas não contra um cliente que não seja navegador.
