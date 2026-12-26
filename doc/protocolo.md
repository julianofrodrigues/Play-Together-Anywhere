# Protocolo do controle

Fonte: `src-tauri/src/protocol.rs` (decodificação) e `src-tauri/controller/controller.js` (codificação). Os dois precisam ficar em sincronia.

## Conexão

`GET /ws` com atualização para WebSocket. Parâmetros na query string:

| Parâmetro | Obrigatório | Descrição |
| --- | --- | --- |
| `cid` | sim | Identificador do aparelho: letras, números, `-` e `_`, até 64 caracteres |
| `resume` | um dos três | Chave de retomada |
| `t` | um dos três | Token do QR Code |
| `pin` | um dos três | Código de 6 dígitos |
| `name` | não | Nome exibido no PC (até 24 caracteres; padrão "Celular") |
| `mode` | não | `xinput` (padrão) ou `dinput`. Tipo do controle virtual criado na entrada (v0.2.1) |

Se vierem várias credenciais, a ordem de uso é `resume`, depois `t`, depois `pin`. Sem nenhuma, o servidor responde 401. Sem `cid`, ou com `mode` diferente de `xinput`/`dinput`, responde 400. Uma requisição com `Origin` diferente do `Host` recebe 403.

Limites: mensagem de até 1024 bytes; 5 s sem receber nada encerram a conexão; mais de 50 pacotes inválidos encerram a conexão.

(v0.5.6) O **modo controle direto** do app (`pad_link.rs`) usa este mesmo `/ws`, com `cid=app-<16 hex>`, o token do QR Code e, nas reconexões, `resume`. Ele não manda `Origin` (cliente que não é navegador). Nada mudou no servidor nem no formato das mensagens.

## (v0.5.5) Mensagens de texto novas no canal "input" da transmissão

Canal de dados `input` de cada conexão de quem assiste (WebRTC, sem ordem e sem retransmissão). Versões antigas ignoram texto desse canal.

| Sentido | Mensagem | Significado |
| --- | --- | --- |
| quem assiste -> quem transmite | `{"type":"pointer","id":0,"action":"down\|move\|up\|cancel\|scroll","x":0..1,"y":0..1,"pressure":1,"dx":0,"dy":0}` | Mouse como dedo na tela do celular. `x`/`y` normalizados sobre a imagem. Valores fora da faixa são limitados, NaN é descartado. Só vale com a permissão do dono. `up`/`cancel` são repetidos 3 vezes |
| quem transmite -> quem assiste | `{"type":"caps","touch":true}` | O mouse pode tocar a tela. Reenviado a cada 1 s (2 s até a v0.5.5); sem aviso por 6,5 s o player desliga o mouse |

Detalhes e segurança: [mobile-host.md](mobile-host.md#2-mouse-do-pc-na-tela-do-celular). O pacote binário de 16 bytes e a sinalização não mudaram. O `HubSnapshot` ganhou `hostSlotReserved` e o `OutgoingView` ganhou `device`, `touchControl` e `profile` (campos opcionais para o frontend).

## Celular para PC: pacote binário

Mensagem WebSocket binária de exatamente **16 bytes**, little-endian.

| Offset | Tamanho | Campo |
| --- | --- | --- |
| 0 | 1 | Versão (`0x01`) |
| 1 | 1 | Flags (ver abaixo) |
| 2 | 2 | Botões (`u16`, máscara) |
| 4 | 1 | LT (0 a 255) |
| 5 | 1 | RT (0 a 255) |
| 6 | 2 | LX (`i16`) |
| 8 | 2 | LY (`i16`, positivo = para cima) |
| 10 | 2 | RX (`i16`) |
| 12 | 2 | RY (`i16`, positivo = para cima) |
| 14 | 2 | Sequência (`u16`, só diagnóstico) |

### Flags

| Bit | Constante | Significado |
| --- | --- | --- |
| `0x01` | `FLAG_PHYSICAL_GAMEPAD` | O estado vem de uma manete física ligada ao celular |
| `0x02` | `FLAG_DINPUT` | O celular quer ser um DualShock 4 (modo D-Input). Sem o bit: Xbox 360 (v0.2.1) |
| demais | | Zerados na decodificação (`FLAGS_VALID`) |

Se o bit D-Input for diferente do modo atual do celular, o PC troca o controle virtual do slot e responde com `mode`. A troca acontece no máximo uma vez por segundo por celular (`MODE_SWITCH_COOLDOWN`). Um pedido dentro do intervalo fica pendente e é aplicado no primeiro pacote depois dele. Enquanto isso, o controle atual continua recebendo os botões.

### Botões

Mesmos valores do XInput, então o repasse ao Xbox 360 virtual é direto. No modo D-Input, o PC converte para o DualShock 4 (ver abaixo).

| Bit | Botão | Bit | Botão |
| --- | --- | --- | --- |
| `0x0001` | D-Pad cima | `0x0200` | RB |
| `0x0002` | D-Pad baixo | `0x1000` | A |
| `0x0004` | D-Pad esquerda | `0x2000` | B |
| `0x0008` | D-Pad direita | `0x4000` | X |
| `0x0010` | Start | `0x8000` | Y |
| `0x0020` | Select | `0x0400` | Home: Guide / PS (desde a v0.2.1; antes era descartado) |
| `0x0040` | L3 | `0x0800` | Sem uso (descartado) |
| `0x0080` | R3 | `0x0100` | LB |

O PC aplica a máscara `VALID` e ignora o bit descartado.

### Conversão para o DualShock 4 (modo D-Input)

Feita por `gamepad::to_ds4`, com os mesmos valores do `DS4_BUTTONS` do ViGEm.

| Estado (XInput) | DualShock 4 |
| --- | --- |
| A / B / X / Y | ✕ (`0x20`) / ○ (`0x40`) / □ (`0x10`) / △ (`0x80`) |
| LB / RB | L1 (`0x100`) / R1 (`0x200`) |
| LT / RT | L2 / R2 analógicos (`0..255`), mais os bits digitais `0x400` / `0x800` quando acima de 0 |
| Select / Start | Share (`0x1000`) / Options (`0x2000`) |
| L3 / R3 | L3 (`0x4000`) / R3 (`0x8000`) |
| Home | PS (campo `special`, `0x01`) |
| D-Pad | Chapéu nos 4 bits baixos: 0 = cima, sentido horário até 7; 8 = solto. Direções opostas se anulam |
| Eixos `i16` | `u8` com centro 128: `(v + 32768) >> 8`. No Y o sinal é invertido, porque no DS4 0 = cima |

### Regras

- Tamanho diferente de 16 ou versão diferente de 1: o pacote é descartado e conta como inválido.
- O celular envia um pacote a cada mudança de estado (no máximo um por quadro de tela) e um a cada segundo mesmo sem mudança.
- O celular não envia se `bufferedAmount` do WebSocket passar de 256 bytes, para não acumular estados velhos em rede lenta.
- O celular envia no máximo 1 pacote a cada 16 ms (`MIN_SEND_INTERVAL_MS`). Mudanças mais rápidas saem no quadro seguinte, sempre com o estado mais recente.
- O PC aplica no máximo 120 pacotes por segundo por conexão (`MAX_PACKETS_PER_WINDOW`, `PacketLimiter` em `server.rs`). Acima disso, guarda só o pacote mais recente e o aplica quando a janela de 1 s vira. Assim o último estado (por exemplo, "soltou o botão") nunca se perde. Pacotes inválidos são recusados antes do limite e continuam contando para `MAX_BAD_PACKETS`.
- Mensagens de texto do celular são ignoradas.

## PC para celular: JSON em texto

Campo `type` define a mensagem.

| `type` | Campos | Quando |
| --- | --- | --- |
| `welcome` | `slot` (1 a 4), `resume`, `padError` (texto ou `null`), (v0.5.5) `mode` (modo real do controle virtual) e `reason` (opcional) | Entrada aceita |
| `slot` | `slot` | O slot do aparelho mudou |
| `mode` | `mode` (`xinput` ou `dinput`), `padError` (texto ou `null`), (v0.5.5) `reason` (opcional) | O PC aplicou uma troca de modo (v0.2.1) |

(v0.5.5) `reason` só aparece quando o PC escolheu o modo no lugar do aparelho. Com `reason`, o aparelho passa a usar `mode` sem gravar como preferência:

| `reason` | Significado |
| --- | --- |
| `xinputFull` | As 4 posições XInput do Windows estão ocupadas. O aparelho está em D-Input (DualShock 4) e deve abrir o controle no layout D-Input |
| `xinputRestored` | Abriu vaga: o aparelho voltou ao XInput que tinha pedido |

Sem `reason`, `mode` só confirma a troca pedida pelo aparelho, como antes. Versões antigas ignoram `mode` no `welcome` e `reason`. Detalhes em [controles.md](controles.md#abertura-direta-em-d-input-no-aparelho-v055).
| `kicked` | `reason` | Desconectado. A conexão fecha em seguida |
| `error` | `code`, `message` | Entrada recusada. A conexão fecha em seguida |

Códigos de `error`:

| `code` | Significado |
| --- | --- |
| `bad-credential` | Token, código ou chave inválidos, ou pareamento encerrado |
| `full` | Os 4 slots estão ocupados e não há quem substituir |
| `bad-client-id` | `cid` com formato inválido |

## Convite de amigo (v0.3.0)

Fonte: `auth.rs` (mensagens e assinaturas), `invite.rs` (links), `peers.rs` (host), `friend.rs` (cliente), `discovery.rs` e `rtc.rs`.

Os pacotes de entrada (16 bytes) são os mesmos de cima. O que muda é como o aparelho entra e por onde viaja.

### Links

| Texto | Formato | Quem gera |
| --- | --- | --- |
| Convite | `pta1:` + JSON em base64url: `v` (1), `h` (Nick#ID e chave do host), `t` (token, 32 hex), `e` (validade, Unix ms), `o` (oferta WebRTC em SDP, opcional) | Host |
| Resposta | `pta1a:` + JSON em base64url: `v`, `k` (resumo do convite), `s` (resposta WebRTC em SDP) | Amigo, só na Internet P2P |

Limites: 16 KB por link. O texto do QR Code tem no máximo 2300 caracteres (`MAX_QR_LEN`).

#### (v0.5.4) QR Code de convite longo

Uma oferta WebRTC com muitos candidatos de rede (várias placas, IPv6, VPN) deixava o link acima de 2300 caracteres, e o convite ficava sem QR Code. Agora o link copiado continua o mesmo, e o QR Code usa a primeira forma que couber (`invite::qr_text`):

| Ordem | Texto do QR Code | `qrScope` em `InviteInfo` |
| --- | --- | --- |
| 1 | O próprio link | `full` |
| 2 | O link com a oferta comprimida no campo novo `z` (DEFLATE + base64url) no lugar de `o` | `full` |
| 3 | O link sem oferta | `lan`: o QR Code vale só na mesma rede; para a Internet, o app pede para enviar o link |

Regras de `z` na leitura (`invite::decode_at`):

- `o` e `z` juntos: convite inválido.
- A descompressão para em 16 KB (`MAX_SDP_LEN`): poucos bytes que viram gigabytes ("bomba de compressão") são recusados sem gastar memória.
- Base64 inválido, DEFLATE inválido, texto que não é UTF-8 ou oferta vazia: convite inválido.
- Versões até a v0.5.3 ignoram `z` (campo desconhecido). Para elas, o QR Code comprimido vale como convite só da rede local.

### Transportes

| Rota | Quando | Observação |
| --- | --- | --- |
| `GET /peer` (WebSocket, porta do servidor local) | LAN Direta | Mensagens de até 8 KB. A origem de navegador (`Origin`) é recusada. Quem vem de endereço público é marcado como Internet |
| Canal de dados WebRTC `pta` (confiável e ordenado) | Internet P2P | STUN público; TURN se houver `network.json` |

Nos dois, o diálogo e os pacotes passam por um `Channel` de mensagens de texto (JSON) e binárias (16 bytes), em `transport.rs`.

### Descoberta na LAN (UDP, porta 47810)

Pergunta (JSON): `{"pta":1,"hint":"<16 hex>"}` (resumo do convite) ou `{"pta":1,"hostKey":"<64 hex>"}` (reconexão de amigo confiável). O cliente envia por broadcast global em cada interface privada e para `127.0.0.1`, e repete uma vez após 600 ms. Resposta (unicast): `{"pta":1,"key":"<chave do host>","port":<porta>}`. O cliente só aceita a resposta se a chave for a do convite e conecta no IP de onde ela veio. O host responde no máximo 20 vezes por segundo.

### Diálogo assinado

Mensagens de texto com `type`:

| Sentido | `type` | Campos |
| --- | --- | --- |
| amigo → host | `hello` | `clientNonce` (32 hex) |
| host → amigo | `challenge` | `nonce` (32 hex), `host` (`nick`, `tag`, `publicKey`), `signature` |
| amigo → host | `joinRequest` | `id` (`nick`, `tag`, `publicKey`), `proof`, `signature` |
| host → amigo | `pending` | O cartão está na tela do dono |
| host → amigo | `welcome` | `slot`, `resume` (vazio para amigos), `padError`, (v0.5.5) `mode` e `reason`. A partir daqui valem as mensagens `slot`, `mode`, `kicked` e `error` da seção anterior |
| host → amigo | `rejected` | `reason` |
| host → amigo | `error` | `code`, `message` |

Assinaturas Ed25519 (hex), sobre texto separado por `|`:

- host: `pta-host-v1|clientNonce|nonce|nick|tag|publicKey`
- amigo: `pta-join-v1|nonce|proof|nick|tag|publicKey`
- `proof` = `SHA-256("pta-invite-v1|token|nonce")` em hex. Vazio quando o amigo entra sem convite (só aceito se ele for confiável).

O cliente confere que `host.publicKey` é a do convite e que a assinatura do host é válida. O host confere a assinatura do amigo, o formato do Nick#ID (chave em hex minúsculo) e a `proof` contra os convites ativos.

Códigos de `error` do diálogo: `bad-message`, `bad-identity`, `bad-signature`, `bad-invite`, `invite-required`, `busy`, `timeout`, `no-identity`, mais `full` e `bad-client-id` do hub.

Tempos: 10 s para o amigo se identificar, 120 s para o dono decidir, 5 min para o dono colar a resposta (Internet P2P), 10 min de validade do convite.

## Transmissão de tela (v0.4.1)

Fonte: `auth.rs` (mensagens), `stream/mod.rs` (regras), `stream/sender.rs` (canal de manetes) e `StreamPlayer.vue` (player).

### Sinalização

Mensagens JSON de texto na **sessão já autenticada** entre os dois PCs (a mesma do convite: WebSocket `/peer` na LAN ou canal de dados `pta` na Internet). Valem nos dois sentidos de sala: o dono pode transmitir para o amigo e o amigo para o dono. Mensagens que chegam por uma sessão que não existe são ignoradas.

| Sentido | `type` | Campos | Significado |
| --- | --- | --- | --- |
| quem transmite → quem assiste | `streamOffer` | `sid` (número da transmissão), `sdp` | Convite ou oferta nova (também a resposta a `streamJoin`) |
| quem assiste → quem transmite | `streamAnswer` | `sid`, `sdp` | Clicou em **Jogar** (até a v0.5.3, **Assistir**); resposta WebRTC |
| quem assiste → quem transmite | `streamLeave` | `sid`, `reason` (opcional) | Saiu, recusou, ou já está assistindo outra transmissão. A transmissão continua para os outros |
| quem assiste → quem transmite | `streamJoin` | `sid` | Quer voltar. Só quem foi convidado para aquele `sid` recebe um `streamOffer` novo |
| quem transmite → quem assiste | `streamStop` | `sid`, `reason` (opcional) | A transmissão acabou para todos (ou o `streamJoin` era de uma transmissão que já acabou) |

Regras:

- O SDP precisa começar com `v=0` e ter até 64 KB. Mensagens de texto acima de 65 KB nem são lidas.
- Cada `streamOffer` vale para uma conexão: depois da resposta, o player precisa de uma oferta nova.
- Um PC assiste a uma transmissão por vez. Uma oferta de outro par enquanto você assiste recebe `streamLeave` com o motivo; se você já saiu da anterior, a nova é aceita.
- Um PC transmite uma fonte por vez, para até 8 pares.
- A v0.4.1 mudou o significado de `streamStop` (antes também era usado por quem assiste) e criou `streamLeave` e `streamJoin`. Não é compatível com a v0.4.0.

### Mídia

Uma conexão WebRTC por amigo, criada por quem transmite (`webrtc-rs`) e respondida pelo `RTCPeerConnection` do WebView2. ICE com os mesmos STUN/TURN de `network.json`.

| Trilha | Codec | Detalhes |
| --- | --- | --- |
| Vídeo | H.264, `packetization-mode=1`, `profile-level-id=42e01f` | Baseline, CBR, até 60 FPS. Quadro-chave a cada 4 s (antes 2 s), quando um amigo conecta e quando o receptor pede (PLI/FIR), no máximo um a cada 500 ms (v0.5.4). Buffer de taxa (VBV) de 3 quadros (v0.5.4). Grupo de mídia (`msid`) `pta-screen` |
| Áudio | Opus 48 kHz, quadros de 10 ms, FEC, DTX | O player acrescenta `stereo=1;sprop-stereo=1` na resposta para receber em estéreo. (v0.5.4) Grupo de mídia próprio, `pta-audio`: o navegador não segura a imagem para sincronizar com o som |

(v0.5.4) **Taxa automática.** Os relatórios de recepção (RTCP Receiver Report) de cada amigo ajustam a taxa dele (`stream::congestion::LossController`): perda acima de 8% corta a taxa proporcionalmente (no máximo uma vez a cada 400 ms, nunca abaixo de 1,5 Mbit/s); perda abaixo de 2% por 1,5 s sobe 8% por passo, até a taxa da rota. Como o codificador é um só, vale o menor limite entre todos (automáticos e pedidos). O painel do PC mostra "rede: até N Mbit/s" ao lado de quem está limitando. Não depende de nada novo do outro lado: todo navegador manda esses relatórios.

### Canal `input` (manetes de quem assiste)

Canal de dados criado por quem transmite, **sem ordem e sem retransmissão** (`ordered: false`, `maxRetransmits: 0`). Cada mensagem binária tem **17 bytes**:

| Offset | Tamanho | Campo |
| --- | --- | --- |
| 0 | 1 | Número da manete de quem assiste: 0 a 3 = manetes do aparelho; (v0.5.4) 4 a 7 = celulares pareados nele e repassados (slot N de lá = manete 3 + N) |
| 1 | 16 | Pacote de 16 bytes descrito acima (versão `0x01`) |

- O player envia quando o estado muda e, sem mudança, a cada 100 ms (um pacote perdido logo é substituído).
- Ao minimizar ou sair, o player manda um pacote neutro para cada manete que estava ativa.
- Mensagens com outro tamanho ou manete fora de 0 a 7 são ignoradas, sem ocupar slot. PCs até a v0.5.3 ignoram as manetes 4 a 7.
- Cada manete ocupa um slot do hub (`PairMethod::Friend`, `client_id` `stream-<24 hex da chave>-<N>`). Se o dono do PC desconectar essa manete no painel **Jogadores**, ela não volta até a próxima conexão. Os celulares repassados aparecem como `Nick#ID 📱N`. A sala continua com 4 jogadores no total.

#### (v0.5.4) Repasse dos celulares de quem assiste

Quem assiste liga o repasse (comando `controllers_relay`) enquanto o player está aberto e visível. Os celulares pareados nele pela página do controle (QR Code ou código; `PairMethod::Qr` e `Code`) deixam de ter controle virtual local, e cada pacote deles, já validado pelo `InputPacket::decode`, chega à interface pelo evento `relay-input` (`{ slot, packet }`). A interface reenvia o estado a cada 100 ms, numera a sequência por celular e manda um pacote neutro quando o repasse desliga ou o celular sai. **Nunca são repassados:** amigos que entraram por Nick#ID e manetes que chegaram por uma transmissão (evita laços e impede usar um aparelho como ponte para outro PC).

#### (v0.5.3) Pedidos em texto no canal `input`

Além das mensagens binárias, quem assiste pode mandar **mensagens de texto** (JSON) curtas no mesmo canal. Hoje existe um pedido só, usado pelo perfil de bitrate/latência do Remote Play no celular:

```json
{ "type": "maxBitrate", "bps": 4000000 }
{ "type": "maxBitrate", "bps": null }
```

| Regra | Onde |
| --- | --- |
| Texto acima de 256 bytes, JSON inválido, `type` desconhecido ou `bps` fora de `u32` é ignorado | `sender::parse_control` |
| `bps` `null` ou `0` tira o limite | `sender::parse_control` |
| O limite fica entre 1 e 50 Mbit/s | `MIN_VIEWER_BITRATE`, `MAX_VIEWER_BITRATE` |
| Uma mudança por amigo a cada 500 ms (o celular reenvia o pedido a cada 3 s, então nada se perde) | `VIEWER_BITRATE_INTERVAL` |
| Só vale para a conexão atual do amigo e some quando ele sai, cai ou é convidado de novo | `StreamService::set_viewer_cap` |
| Taxa efetiva = a menor entre a da rota (20 Mbit/s LAN, 8 Mbit/s Internet) e os limites pedidos. Quem assiste **só consegue baixar**, nunca subir acima da rota | `stream::effective_bitrate` |

O codificador é um só para todos os que assistem, então o pedido mais baixo vale para todos. O painel **Transmissão de tela** do PC mostra "pediu até N Mbit/s" ao lado de quem pediu.

**Compatibilidade:** PCs até a v0.5.2 ignoram mensagens de texto nesse canal (só liam binário). Um celular v0.5.3 assistindo a um PC antigo continua funcionando, só sem o limite de taxa (o buffer do perfil continua valendo, porque é aplicado no próprio celular).

(v0.5.4) Segundo pedido, a **largura máxima** da imagem que a tela de quem assiste aproveita (o lado maior da tela, em pixels físicos). O Remote Play manda junto com o perfil:

```json
{ "type": "maxWidth", "px": 1920 }
{ "type": "maxWidth", "px": null }
```

- `px` `null` ou `0` tira o limite; outros valores ficam entre 640 e 7680 (`MIN_VIEWER_WIDTH`, `MAX_VIEWER_WIDTH`). Texto como `"1920"` ou número negativo é ignorado.
- Uma mudança por amigo a cada 500 ms, só na conexão atual, e some quando ele sai.
- Vale a menor largura entre todos, nunca acima da largura da rota (2560 px na LAN, 1920 px na Internet). Se a imagem de origem passar dela, é reduzida pela metade (`media::capture_scale`).
- Não existe pedido em texto para a taxa automática: ela só vem dos relatórios RTCP da própria conexão.

## (v0.6.0) TV na mesma rede (`/tv/ws`)

A página da TV fala com o PC por um WebSocket próprio (`GET /tv/ws`, só da rede local e da mesma origem). Depois de aprovada, ela recebe as mesmas mensagens de transmissão dos amigos (`streamOffer`, `streamStop`) e responde com `streamAnswer`, `streamLeave` e `streamJoin`. Mensagens novas: `hello`, `code`, `approved`, `rejected`, `kicked`, `route`, `mseInit` e a mídia binária da rota MSE. A tabela completa está em [tv.md](tv.md#protocolo-da-página-tvws).

Para os amigos nada mudou: o `stream_start` ganhou o argumento opcional `audio` (de onde vem o som, [som.md](som.md)), que fica só no aparelho que transmite.

## Como alterar o protocolo

1. Aumente `PROTOCOL_VERSION` em `protocol.rs` e `controller.js` se o layout mudar de forma incompatível. Dar significado a um bit que antes era ignorado é compatível: a v0.2.1 fez isso com o Home e o D-Input e manteve a versão `0x01`.
2. Atualize `decode`/`encode` e os testes de `protocol.rs`.
3. Atualize `encode()` e as constantes em `controller.js`. O teste `controller_js_constants_match_protocol` falha se as constantes dos dois lados divergirem.
4. Atualize esta página.
