# Testes

## Como rodar

```bash
cd src-tauri
cargo test          # testes do backend
cd ..
npx vue-tsc --noEmit   # verificação de tipos do frontend (também: npm run typecheck)
npm run test:controller   # página do celular num navegador real (Node 22+ e Chrome/Edge/Chromium)
```

Se o navegador não estiver num caminho padrão, defina `CHROME_PATH` com o caminho do executável.

## Último resultado verificado (v0.2.1, com as correções de flicker)

| Verificação | Resultado |
| --- | --- |
| `cargo test` | 43 testes, 43 passaram (os 22 da v0.2.0 continuam passando) |
| `npm run test:controller` | 25 testes, 25 passaram (Chrome headless no Windows) |
| `cargo build` | Sem warnings |
| `vue-tsc --noEmit` | Sem erros |
| `vite build` | Sem erros |
| `node --check src-tauri/controller/controller.js` | Sem erros de sintaxe |

Rodado em Windows. Os testes do Hub e do servidor usam o `MockBackend`, então não precisam do ViGEmBus.

## Testes do backend (43)

### `identity.rs` (5)

| Teste | O que garante |
| --- | --- |
| `nick_validation` | Tamanho 3 a 20, caracteres permitidos, espaços nas pontas removidos, `#` e espaços internos recusados |
| `create_generates_four_digit_tag_and_keys` | Sufixo com 4 dígitos, `display_name` no formato `Nick#0000`, chave pública com 64 caracteres hex |
| `identity_persists_and_is_not_recreated` | `get` devolve a identidade criada e `create` falha se já existe |
| `corrupted_record_is_never_overwritten` | Registro corrompido gera erro e nunca é sobrescrito |
| `serialized_public_identity_has_no_secret` | O JSON público não contém segredo |

### `protocol.rs` (6)

| Teste | O que garante |
| --- | --- |
| `roundtrip` | `encode` seguido de `decode` devolve o mesmo pacote, com valores extremos |
| `known_layout` | Bytes fixos decodificam para os campos esperados (confere os offsets) |
| `rejects_bad_packets` | Tamanho 15 e 17 e versão 2 são recusados |
| `keeps_home_and_drops_unused_button_bit` | Home (`0x0400`) é mantido; `0x0800` é descartado. Substitui `drops_guide_and_unused_bits` da v0.2.0 |
| `dinput_flag_and_unknown_flags` | Bit D-Input lido; flags desconhecidas zeradas |
| `v020_packet_still_means_the_same` | Um pacote da v0.2.0 tem o mesmo significado (compatibilidade) |

### `gamepad.rs` (7)

| Teste | O que garante |
| --- | --- |
| `ds4_neutral_state` | Estado neutro: eixos em 128, D-Pad solto (`8`), gatilhos e PS zerados |
| `ds4_face_shoulder_and_menu_buttons` | A→✕, B→○, X→□, Y→△, LB→L1, RB→R1, Select→Share, Start→Options, L3, R3 |
| `ds4_home_is_ps_button` | Home vira o botão PS (`special`) |
| `ds4_dpad_eight_directions` | As 8 direções do chapéu; direções opostas se anulam |
| `ds4_axes_and_triggers` | Eixos nos extremos, Y invertido, gatilhos analógicos e bits digitais L2/R2 |
| `pad_kind_from_query` | Só `xinput` e `dinput` são aceitos (diferencia maiúsculas) |
| `mock_tracks_kind_and_unplug` | O backend simulado registra o tipo e a remoção do controle |

### `controllers.rs` (16)

| Teste | O que garante |
| --- | --- |
| `rejects_without_pairing_or_wrong_token` | Sem pareamento ou com token errado, recusa. `stop_pairing` limpa o pareamento |
| `qr_fills_from_p1_and_code_from_p4` | Prioridade de slots por método |
| `full_room_qr_replaces_latest_code_device` | Com a sala cheia, QR expulsa o último por código. Código não expulsa ninguém. Sem ninguém por código, devolve "Sala cheia" |
| `wrong_pin_attempts_rotate_the_pin` | 5 erros trocam o código, e o código antigo deixa de valer |
| `resume_returns_to_same_slot_even_after_pairing_ends` | Retomada devolve o mesmo slot depois de o pareamento acabar. Chave de outro aparelho é recusada |
| `input_reaches_virtual_pad_and_tracks_source` | Pacote chega ao controle virtual, pacote curto é recusado, origem vira `gamepad` |
| `move_swaps_devices_and_notifies_phones` | Troca de slots, aviso aos dois celulares, mover para slot livre, slot 5 recusado |
| `disconnect_kicks_and_revokes_resume` | Desconectar envia `kicked`, libera o slot e revoga a chave. Fechamento tardio não quebra nada |
| `same_phone_reconnecting_replaces_old_connection` | Mesmo `cid` substitui a conexão antiga, mantém o slot, e o fechamento tardio não derruba a nova |
| `names_and_ids_are_sanitized` | Nome vazio vira "Celular", caracteres de controle somem, limite de 24, `cid` inválido é recusado |
| `home_button_reaches_virtual_pad` | O Home chega ao controle virtual |
| `join_in_dinput_creates_ds4_directly` | Entrar em D-Input cria só o DS4, sem um Xbox 360 antes |
| `mode_flag_recreates_pad_and_tells_phone` | O bit D-Input troca o controle, solta e remove o antigo, entrega o estado ao novo e envia `mode` ao celular |
| `mode_switch_is_rate_limited` | **Segurança:** 100 trocas seguidas geram só 1 recriação |
| `move_keeps_each_device_mode` | Trocar slots mantém o modo de cada celular |
| `leaving_unplugs_the_virtual_pad` | Sair remove o controle virtual |

### `server.rs` (9)

| Teste | O que garante |
| --- | --- |
| `serves_controller_page_with_security_headers` | Servidor sobe, `/health` responde `ok`, `/` traz CSP e `Referrer-Policy`, `/controller.js` responde 200 |
| `websocket_end_to_end` | WebSocket real: token errado recebe `error`; token certo recebe `welcome` no slot 1; pacote chega ao controle virtual; nome é registrado; desconectar envia `kicked` e libera o slot |
| `websocket_dinput_mode_and_home_button` | WebSocket real com `mode=dinput`: cria o DS4, e o Home chega sem recriar o controle |
| `rejects_foreign_origin` | **Segurança:** `Origin` de outro site ou de outra porta recebe 403; a mesma origem é aceita (101) |
| `rejects_missing_credential_and_invalid_mode` | **Segurança:** sem credencial dá 401; sem `cid` ou com `mode` inválido dá 400; nenhum slot é ocupado |
| `oversized_and_garbage_messages_drop_the_connection` | **Segurança:** mensagem de 4 KB ou mais de 50 pacotes inválidos encerram a conexão, liberam o slot, e nada chega ao controle |
| `serves_shared_palette_and_only_known_routes` | `/tokens.css` servido como CSS com os dois temas. **Segurança:** caminhos com `..`, `%2e%2e` e arquivos do projeto dão 404 |
| `controller_page_has_no_external_resources` | **Segurança:** HTML, JS e CSS do celular não referenciam nada fora do PC |
| `controller_js_constants_match_protocol` | Bits de botão, flags e versão do `controller.js` iguais aos do Rust |

## Testes da página do celular (25)

Arquivo: `tests/controller-ui.test.mjs`, com o apoio de `tests/support/browser.mjs`.

- **Ambiente:** abre a página num Chrome/Edge headless que emula um celular em paisagem (844 × 390, toque com até 5 dedos) e dispara toques reais pelo DevTools Protocol.
- **Servidor:** a página é servida com as mesmas rotas e a mesma CSP do `server.rs`.
- **Comunicação:** o WebSocket é trocado por um falso que só registra os pacotes enviados.
- **Manete física:** é simulada substituindo `navigator.getGamepads`.
- **Dependências:** nenhuma nova; usa `node:test` e o navegador instalado.

| Grupo | Teste | O que garante |
| --- | --- | --- |
| Flicker | `dark-redmagic / xinput`, `dark-redmagic / dinput`, `light-xbox360 / xinput`, `light-xbox360 / dinput` | Nos 2 temas × 2 layouts, cada um dos 13 controles (LB, RB, L3, R3, Select, Home, Start, A, B, X, Y, LT, RT) é apertado e o dedo "treme" 40 vezes a 1 px da borda. O botão não pode soltar e apertar de novo nos pacotes, e a classe muda exatamente 2 vezes (aperta e solta). **Com o código antigo, todos os 13 falhavam**, com 3 a 9 bounces por toque |
| Flicker | `o estado pressionado não muda o tamanho nem a posição do botão` | RB e L3 pressionados têm o mesmo retângulo que soltos |
| Toque | `multitoque: A + RB + analógico esquerdo ao mesmo tempo` | 3 dedos: `A|RB` e LX no máximo; ao soltar, tudo volta a zero |
| Toque | `arrastar o dedo de X para A troca o botão pressionado` | O deslizar entre botões continua funcionando |
| Toque | `D-Pad: diagonal e troca de direção sem soltar` | Diagonal cima+direita; depois esquerda; ao soltar, zero |
| Rótulos | `Select, Start e Home iguais nos dois layouts` | "⧉ Select", "☰ Start", "Home" |
| Rótulos | `ombros e botões de ação mudam com o layout` | LT/LB/RB/RT ↔ L2/L1/R1/R2; botões de ação só com símbolo no PS |
| Ícones | `centralizados no botão e com a mesma proporção do ✕` | Cada SVG centrado no botão (< 0,75 px), mesma caixa do ✕, desenho centrado em (12, 12) ± 0,5 e tamanho entre 0,9× e 1,2× o do ✕ |
| Cores | `paleta do celular igual à do PC` (×2 temas) | 9 tokens de cor lidos direto do `src/styles/tokens.css` e comparados com os da página |
| Cores | `sem verde no layout PlayStation` (×2 temas) | Nenhuma cor de texto, fundo, borda ou traço de SVG visível é verde |
| Cores | `tema Claro + PlayStation usa destaque azul; …` | Azul no PlayStation; o verde do PC continua no Xbox |
| Cores | `tema Escuro: contornos vermelhos de 2 px …` | RB com borda de 2 px `#B91C1C`; fundo não é preto absoluto |
| Pacotes | `Home em XInput e ✕ em D-Input: …` | 16 bytes, versão 1, Home = `0x0400`, bit D-Input, `mode` na URL |
| Barra | `botões de modo e tema trocam, salvam e mudam o pacote` | `data-layout`, `data-theme`, `localStorage` e o bit D-Input no pacote seguinte |
| Layout | `todo controle recebe o toque em toda a sua área (nada por cima)` | 9 pontos de cada controle chegam ao próprio controle. Pegou a dica por cima do D-Pad |
| Layout | `a barra do topo não fica sobre nenhum controle` | Nos dois layouts |
| Manete | `conectar esconde os botões da tela; desconectar os devolve` | Botões 0 e 16 viram `A|Home`, com as flags de manete e D-Input; ao desconectar, estado neutro e botões de volta |
| **Segurança** | `valores salvos adulterados voltam ao padrão e não viram HTML` | `pta.theme` e `pta.mode` com HTML/JS injetado voltam ao padrão; nenhum elemento é criado e nenhum script roda |
| **Segurança** | `nenhuma violação da CSP do servidor ao usar o controle` | Nos 4 temas e layouts, com toque e troca de tema, nenhum `securitypolicyviolation` |
| **Segurança** | `o token do QR Code sai da barra de endereço` | `?t=…` é removido da URL ao abrir |

A CSP do servidor de teste é uma cópia da de `server.rs`. Se a CSP do servidor mudar, atualize as duas.

## O que não tem teste automatizado

| Área | Situação |
| --- | --- |
| Frontend Vue (telas, composables) | Sem testes. Só verificação de tipos |
| `controller.js`: reconexão, tela de código, vibração, tela cheia | Sem teste. Toque, manete, layout, tema e cores são cobertos por `npm run test:controller` |
| Comportamento em celular real (Android/iOS) | O teste emula toque no Chrome de desktop. Navegadores de celular podem diferir (por exemplo, no raio do toque) |
| Backend ViGEmBus real (Xbox 360 e DS4) | Só no Windows com o driver. A conversão para DS4 é testada, mas o envio ao driver não |
| Expiração do pareamento por tempo (10 min) | Sem teste. Depende de relógio real |
| Troca de modo depois do intervalo de 1 s | Sem teste. Depende de relógio real; só o bloqueio dentro do intervalo é testado |
| Tempo de silêncio de 5 s | Sem teste |
| `start_pairing` do servidor (QR em SVG, escolha de rede) | Sem teste. Depende das interfaces de rede da máquina |
| Troca de tema e persistência | Sem teste |

## Verificação manual

Itens que o mantenedor confirmou rodando a v0.2.0 com celulares reais: pareamento por QR Code e por código, troca de slots, desconexão pelo PC, detecção de manete física e controle virtual nos jogos. Os resultados não ficaram registrados em arquivo. Ao repetir, anote a data e o ambiente aqui.

### Roteiro para a v0.2.1 (ainda não executado)

| # | Passo | Esperado |
| --- | --- | --- |
| 1 | Parear um celular, sem tocar em nada | Funciona como na v0.2.0 (XInput, tema Escuro) |
| 2 | Tocar em **🎮 XInput (Xbox)** | Botões viram △ ○ ✕ □, L1/R1, L2/R2; Select, Start e Home continuam iguais; nada verde no tema Claro. O PC mostra "D-Input (PS4)". O Windows (`joy.cpl`) mostra um "Wireless Controller" no lugar do Xbox 360 |
| 3 | Apertar ✕ e mexer os analógicos em um jogo ou no `joy.cpl` | Respondem como Cross e analógicos |
| 4 | Com a Steam aberta e um jogo rodando, apertar **PS** e depois, em XInput, **Xbox** | Abre o overlay da Steam nos dois modos (no DS4, com o suporte a PlayStation ativado na Steam) |
| 5 | Tocar em **🌙 Escuro** | Tudo fica creme/verde, com as mesmas cores do tema Claro do PC |
| 6 | Recarregar a página | Modo e tema continuam os escolhidos |
| 7 | Trocar de slot no PC um celular em D-Input com um em XInput | Cada um continua no seu modo |
| 8 | Ligar uma manete Bluetooth com o celular em D-Input | Botões da tela somem, e a manete controla o DS4 virtual |
| 9 | Segurar RB e L3 com o polegar perto da borda, nos dois temas | A tela não pisca; no PC o botão fica apertado sem interrupção |

## Candidatos a próximos testes

1. Hub com relógio injetável, para cobrir a expiração do pareamento e a troca de modo depois do intervalo.
2. Teste do servidor para o tempo de silêncio.
3. Vitest para `useTheme` e para os componentes `PlayerSlots` e `PairingDialog`.
4. Reconexão do `controller.js` (fechar o WebSocket falso e conferir a retomada) em `tests/controller-ui.test.mjs`.
