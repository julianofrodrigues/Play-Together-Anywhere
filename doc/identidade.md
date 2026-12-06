# Identidade local

Implementação: `src-tauri/src/identity.rs`.

## Formato

`Nick#0000`, por exemplo `Juliano#4821`.

- **Nick:** de 3 a 20 caracteres. Aceita letras (inclusive acentuadas), números, `_` e `-`. Espaços nas pontas são removidos. A mesma regra existe em `OnboardingView.vue` e no Rust. O Rust é quem decide.
- **Sufixo:** número aleatório de 0000 a 9999, sempre com 4 dígitos. Vem do gerador aleatório do sistema (`OsRng`).
- **Chaves:** par Ed25519. A chave pública é exibida (hex, 64 caracteres). A tela principal mostra os 16 primeiros como impressão digital.

O sufixo não é único globalmente. A unicidade real virá da chave pública, em etapas futuras.

## Armazenamento

Um único segredo no cofre nativo do sistema:

| Sistema | Cofre |
| --- | --- |
| Windows | Credential Manager |
| macOS | Keychain |
| Linux | Secret Service |

- Serviço: `org.playtogetheranywhere.app`. Conta: `local-identity`.
- Conteúdo: JSON com `version`, `nick`, `tag`, `public_key`, `secret_key`, `created_at`.
- A proteção por criptografia é feita pelo cofre do SO, vinculada ao usuário do sistema. O app não implementa criptografia própria para o armazenamento.
- No Windows, o Credential Manager limita o segredo a 2560 bytes. O registro atual tem cerca de 250 bytes.

## Regras de criação

1. Se já existe um registro, `create_identity` falha com "Já existe uma identidade neste computador." Nada é sobrescrito.
2. Se existe um registro ilegível ou de versão desconhecida, `get_identity` e `create_identity` falham com erro de corrupção. O app não cria uma identidade nova por cima, porque o registro pode ser recuperável.
3. Criações simultâneas são serializadas por um `Mutex`.
4. A identidade só é recriada se o item do cofre for apagado (por exemplo, formatação ou remoção manual).

## Como testar sem o cofre real

O código usa o trait `Vault`. Em produção, `OsVault` usa o cofre do SO. Nos testes, `MemoryVault` guarda em memória.

## Assinatura (v0.3.0)

- `IdentityService::sign(mensagem)` assina com a chave privada (Ed25519) e devolve a assinatura em hex (128 caracteres). A chave é lida do cofre só durante a chamada e não sai do backend.
- `verify_signature(chave_pública, mensagem, assinatura)` usa `verify_strict` (recusa assinaturas maleáveis).
- Sem identidade criada, `sign` falha com "Crie sua identidade (Nick#ID)…" (`IdentityError::Missing`).
- O uso da assinatura no convite de amigos está em [protocolo.md](protocolo.md), seção "Convite de amigo".
- Para a rede, a chave pública deve estar em **hex minúsculo** (`PeerId::validate`): a mesma chave não pode aparecer com duas grafias.

## Limitações conhecidas

- Não há exportação nem backup da identidade. Perdendo o item do cofre, a identidade se perde.
- Não há troca de Nick depois da criação.
- O Nick#ID é escolhido pela pessoa e não é único: quem identifica de verdade é a chave pública (impressão digital). A lista de confiáveis (`trust.json`) guarda Nick#ID e chave juntos.
- Segredos em memória não são zerados após o uso.
