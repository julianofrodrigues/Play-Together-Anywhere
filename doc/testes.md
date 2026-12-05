# Testes

## Como rodar

```bash
cd src-tauri
cargo test          # testes do backend
cd ..
npx vue-tsc --noEmit   # verificação de tipos do frontend (também: npm run typecheck)
```

## Último resultado verificado

| Verificação | Resultado |
| --- | --- |
| `cargo test` | 22 testes, 22 passaram |
| `vue-tsc --noEmit` | Sem erros |

Rodado em Windows. Os testes do Hub e do servidor usam o `MockBackend`, então não precisam do ViGEmBus.

## Testes do backend (22)

### `identity.rs` (5)

| Teste | O que garante |
| --- | --- |
| `nick_validation` | Tamanho 3 a 20, caracteres permitidos, espaços nas pontas removidos, `#` e espaços internos recusados |
| `create_generates_four_digit_tag_and_keys` | Sufixo com 4 dígitos, `display_name` no formato `Nick#0000`, chave pública com 64 caracteres hex |
| `identity_persists_and_is_not_recreated` | `get` devolve a identidade criada e `create` falha se já existe |
| `corrupted_record_is_never_overwritten` | Registro corrompido gera erro e nunca é sobrescrito |
| `serialized_public_identity_has_no_secret` | O JSON público não contém segredo |

### `protocol.rs` (4)

| Teste | O que garante |
| --- | --- |
| `roundtrip` | `encode` seguido de `decode` devolve o mesmo pacote, com valores extremos |
| `known_layout` | Bytes fixos decodificam para os campos esperados (confere os offsets) |
| `rejects_bad_packets` | Tamanho 15 e 17 e versão 2 são recusados |
| `drops_guide_and_unused_bits` | Bits `0x0400` e `0x0800` são descartados |

### `controllers.rs` (10)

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

### `server.rs` (3)

| Teste | O que garante |
| --- | --- |
| `serves_controller_page_with_security_headers` | Servidor sobe, `/health` responde `ok`, `/` traz CSP e `Referrer-Policy`, `/controller.js` responde 200 |
| `websocket_end_to_end` | WebSocket real: token errado recebe `error`; token certo recebe `welcome` no slot 1; pacote chega ao controle virtual; nome é registrado; desconectar envia `kicked` e libera o slot |
| `rejects_foreign_origin` | `Origin` de outro site recebe 403 |

## O que não tem teste automatizado

| Área | Situação |
| --- | --- |
| Frontend Vue (telas, composables) | Sem testes. Só verificação de tipos |
| `controller.js` (toque, manete, reconexão) | Sem testes. Verificado manualmente |
| Backend ViGEmBus real | Só no Windows com o driver. Verificado manualmente |
| Expiração do pareamento por tempo (10 min) | Sem teste. Depende de relógio real |
| Tempo de silêncio de 5 s e limite de 50 pacotes inválidos | Sem teste |
| `start_pairing` do servidor (QR em SVG, escolha de rede) | Sem teste. Depende das interfaces de rede da máquina |
| Troca de tema e persistência | Sem teste |

## Verificação manual

Itens que o mantenedor confirmou rodando o app com celulares reais: pareamento por QR Code e por código, troca de slots, desconexão pelo PC, detecção de manete física e controle virtual nos jogos. Os resultados não ficaram registrados em arquivo. Ao repetir, anote a data e o ambiente aqui.

## Candidatos a próximos testes

1. Hub com relógio injetável, para cobrir expiração do pareamento.
2. Teste do servidor para o limite de pacotes inválidos e para o tempo de silêncio.
3. Vitest para `useTheme` e para os componentes `PlayerSlots` e `PairingDialog`.
