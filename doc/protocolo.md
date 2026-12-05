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

Se vierem várias credenciais, a ordem de uso é `resume`, depois `t`, depois `pin`. Sem nenhuma, o servidor responde 401. Uma requisição com `Origin` diferente do `Host` recebe 403.

Limites: mensagem de até 1024 bytes; 5 s sem receber nada encerram a conexão; mais de 50 pacotes inválidos encerram a conexão.

## Celular para PC: pacote binário

Mensagem WebSocket binária de exatamente **16 bytes**, little-endian.

| Offset | Tamanho | Campo |
| --- | --- | --- |
| 0 | 1 | Versão (`0x01`) |
| 1 | 1 | Flags. Bit 0 = estado vem de manete física |
| 2 | 2 | Botões (`u16`, máscara) |
| 4 | 1 | LT (0 a 255) |
| 5 | 1 | RT (0 a 255) |
| 6 | 2 | LX (`i16`) |
| 8 | 2 | LY (`i16`, positivo = para cima) |
| 10 | 2 | RX (`i16`) |
| 12 | 2 | RY (`i16`, positivo = para cima) |
| 14 | 2 | Sequência (`u16`, só diagnóstico) |

### Botões

Mesmos valores do XInput, então o repasse ao controle virtual é direto.

| Bit | Botão | Bit | Botão |
| --- | --- | --- | --- |
| `0x0001` | D-Pad cima | `0x0200` | RB |
| `0x0002` | D-Pad baixo | `0x1000` | A |
| `0x0004` | D-Pad esquerda | `0x2000` | B |
| `0x0008` | D-Pad direita | `0x4000` | X |
| `0x0010` | Start | `0x8000` | Y |
| `0x0020` | Select | `0x0400` | Guide (descartado) |
| `0x0040` | L3 | `0x0800` | Sem uso (descartado) |
| `0x0080` | R3 | `0x0100` | LB |

O PC aplica a máscara `VALID` e ignora os bits descartados.

### Regras

- Tamanho diferente de 16 ou versão diferente de 1: o pacote é descartado e conta como inválido.
- O celular envia um pacote a cada mudança de estado (no máximo um por quadro de tela) e um a cada segundo mesmo sem mudança.
- O celular não envia se `bufferedAmount` do WebSocket passar de 256 bytes, para não acumular estados velhos em rede lenta.
- Mensagens de texto do celular são ignoradas.

## PC para celular: JSON em texto

Campo `type` define a mensagem.

| `type` | Campos | Quando |
| --- | --- | --- |
| `welcome` | `slot` (1 a 4), `resume`, `padError` (texto ou `null`) | Entrada aceita |
| `slot` | `slot` | O slot do aparelho mudou |
| `kicked` | `reason` | Desconectado. A conexão fecha em seguida |
| `error` | `code`, `message` | Entrada recusada. A conexão fecha em seguida |

Códigos de `error`:

| `code` | Significado |
| --- | --- |
| `bad-credential` | Token, código ou chave inválidos, ou pareamento encerrado |
| `full` | Os 4 slots estão ocupados e não há quem substituir |
| `bad-client-id` | `cid` com formato inválido |

## Como alterar o protocolo

1. Aumente `PROTOCOL_VERSION` em `protocol.rs` e `controller.js` se o layout mudar de forma incompatível.
2. Atualize `decode`/`encode` e os testes de `protocol.rs`.
3. Atualize `encode()` e as constantes em `controller.js`.
4. Atualize esta página.
