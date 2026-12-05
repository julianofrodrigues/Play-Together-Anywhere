# Controles de celular

Implementação: `src-tauri/src/controllers.rs` (Hub), `src-tauri/src/gamepad.rs` (controle virtual), `src-tauri/src/server.rs` (rede) e `src-tauri/controller/` (página do celular).

Para o guia de uso, veja o [README da raiz](../README.md).

## Papéis

| Peça | Responsabilidade |
| --- | --- |
| `controller/` | Desenha o controle no celular, lê toque e manete física, envia pacotes |
| `server.rs` | Serve a página, abre o WebSocket, valida `Origin`, limites e tempo de silêncio |
| `Hub` | Decide quem entra, em qual slot, e repassa a entrada ao controle virtual |
| `gamepad.rs` | Cria e destrói controles Xbox 360 virtuais |
| Frontend Vue | Mostra o QR Code e os slots; envia mover e desconectar |

## Slots

- Quatro slots fixos (P1 a P4). Cada slot ocupado tem um controle virtual próprio.
- O controle virtual pertence ao **slot**, não ao celular. Ao trocar dois celulares de slot, cada controle virtual continua no mesmo lugar. O Hub só reatribui os aparelhos e envia estado neutro ao controle virtual para o jogo não herdar botões pressionados.
- O controle virtual é criado quando o celular entra e removido quando ele sai. Ao remover, o estado é zerado e o dispositivo é desligado.
- Se o backend falhar ao criar o controle (por exemplo, sem ViGEmBus), o celular continua conectado. O erro aparece no cartão do slot (`padError`) e em um aviso no celular.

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

## Mesmo aparelho, duas conexões

Se o mesmo `cid` entra de novo (outra aba, reconexão rápida), a conexão antiga recebe `kicked` e a nova ocupa o mesmo slot. O fechamento tardio da conexão antiga é ignorado e não derruba a nova.

## Mover e desconectar (PC)

- `controller_move(id, slot)`: se o slot de destino estiver ocupado, os dois aparelhos trocam. Cada celular afetado recebe `{"type":"slot","slot":N}`. As chaves de retomada são atualizadas para o slot novo.
- `controller_disconnect(id)`: o celular recebe `kicked` ("Desconectado pelo PC.") e a chave de retomada é revogada.

## Origem da entrada

O bit 0 de `flags` indica manete física. O Hub registra isso como `source` (`touch` ou `gamepad`) e o painel mostra o selo correspondente.

## Controle virtual por sistema

| Sistema | Backend | Observação |
| --- | --- | --- |
| Windows | `VigemBackend` (crate `vigem-client`) | Xbox 360 com fio. Exige o driver ViGEmBus |
| Linux, macOS | `MockBackend` | Guarda o último estado, sem dispositivo real. O painel mostra "Modo de desenvolvimento" |

- No Windows, a conexão com o driver é feita na primeira criação de controle e reutilizada. Se o driver não existir, a próxima criação tenta de novo, então instalar o driver com o app aberto funciona.
- O índice XInput (`xinputIndex`) vem do driver e pode diferir de P1 a P4.
- `VigemPad` implementa `Send` manualmente (`unsafe`). Os handles do Windows podem trocar de thread, e todo acesso passa pelo mutex do Hub.

## Página do celular

- HTML, CSS e JavaScript puros, sem build.
- Toque: pointer events com suporte a vários dedos. Arrastar o dedo entre botões troca o botão pressionado. Analógicos têm zona morta de 8%.
- D-Pad com 8 setores (diagonais).
- Manete física: lida pela Gamepad API (mapeamento `standard`). Ao detectar uma, os botões da tela somem. Ao perder, voltam.
- Envia um pacote a cada mudança (no máximo um por quadro) e um a cada segundo como sinal de vida.
- Ao ir para segundo plano, solta todos os botões e envia estado neutro.
- Reconexão automática com espera crescente de 1 s até 8 s.
- Vibração (se disponível), tela cheia, trava de orientação e bloqueio de suspensão da tela (só em HTTPS, então normalmente indisponível).

## Segurança

| Medida | Onde |
| --- | --- |
| Credencial obrigatória para o WebSocket | `controllers.rs` / `server.rs` |
| Comparação em tempo constante de token, código e chave | `ct_eq` |
| Verificação de `Origin` (recusa outros sites com 403) | `same_origin` |
| Mensagens acima de 1024 bytes recusadas | `MAX_WS_MESSAGE` |
| Conexão sem tráfego por 5 s é encerrada e o slot liberado | `IDLE_TIMEOUT` |
| Mais de 50 pacotes inválidos derrubam a conexão | `MAX_BAD_PACKETS` |
| `cid` restrito a letras, números, `-` e `_` (até 64) | `valid_client_id` |
| Nome sem caracteres de controle, até 24 caracteres | `sanitize_name` |
| CSP restritiva e `Referrer-Policy: no-referrer` na página | `index()` em `server.rs` |
| Token removido da barra de endereço ao abrir | `controller.js` |
| Cabeçalho `Host` só entra na CSP se tiver formato seguro | `safe_host` |

Limitações conhecidas:

- O tráfego não é criptografado. Qualquer dispositivo na mesma rede que veja o QR Code ou o código pode entrar enquanto o pareamento estiver ativo.
- O servidor escuta em todas as interfaces, não só na rede privada. O firewall do Windows pergunta pelo perfil de rede na primeira execução.
- Não há limite de tentativas de código por IP, só por pareamento (5 erros trocam o código).
- A verificação de `Origin` protege contra páginas de outros sites, mas não contra um cliente que não seja navegador.
