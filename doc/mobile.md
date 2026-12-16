# Mobile (Android e iOS): v0.5.1-mobile-base

> **v0.5.5:** o celular também transmite a tela e o som, o mouse do PC toca a tela e outros celulares jogam pelo Hub. Tudo isso está em [mobile-host.md](mobile-host.md). Este arquivo descreve a base (v0.5.1).

O app do celular é **o mesmo app do Desktop**: o mesmo backend Rust (`src-tauri/src`), os mesmos componentes Vue, composables, design tokens (Modo Escuro e Modo Claro) e a mesma lógica de rede e sessão. Não há um segundo código de interface. As diferenças são poucas e ficam isoladas:

| Peça | Arquivo | Desktop | Celular |
| --- | --- | --- | --- |
| Detecção da plataforma | `src/composables/usePlatform.ts` | `<html data-platform="desktop">` | `<html data-platform="mobile">` |
| Layout touch-first | `src/styles/mobile.css` | não se aplica (todas as regras exigem `data-platform="mobile"`) | alvos de 44 px, áreas seguras, colunas empilhadas |
| Deep Links | `src/composables/useInviteIntake.ts`, `deepLink.ts` | desligado | `tauri-plugin-deep-link` |
| Leitura de QR Code | `useInviteIntake.ts`, botão em `FriendRoom.vue` | botão não aparece | `tauri-plugin-barcode-scanner` |
| Cofre da identidade | `src-tauri/src/identity.rs` (`OsVault`) | Windows Credential Manager / macOS Keychain / Secret Service | Android Keystore / iOS Keychain |
| Plugins Rust | `src-tauri/Cargo.toml` | não compilados | só em `cfg(any(target_os = "android", target_os = "ios"))` |
| Permissões | `src-tauri/capabilities/mobile.json` | ignorado (`platforms: android, iOS`) | Deep Link e câmera |

## Paridade de funcionalidades

| Funcionalidade | Desktop | Celular | Observação |
| --- | --- | --- | --- |
| Identidade Nick#ID com chave Ed25519 | ✅ | ✅ | Mesmo registro JSON, mesmo cofre nativo do sistema, nada na nuvem |
| Criar convite (link e QR Code) | ✅ | ✅ | Mesma janela **Convidar amigo** |
| Entrar com link colado | ✅ | ✅ | |
| Ler o QR Code do convite pela câmera | ➖ | ✅ | Botão **📷 Ler QR Code do convite** |
| Abrir o app direto por um convite (Deep Link) | ➖ | ✅ | `pta1:` e App Links / Universal Links |
| Fila de aprovação (Aceitar / Recusar) | ✅ | ✅ | Mesmos cartões |
| Amigos confiáveis | ✅ | ✅ | |
| LAN Direta e Internet P2P (WebRTC) | ✅ | ✅ | Mesmo código (`friend.rs`, `peers.rs`, `rtc.rs`) |
| Slots P1–P4 (mover, desconectar) | ✅ | ✅ | No celular, o seletor P1–P4 substitui o arrastar |
| Modo Escuro / Modo Claro | ✅ | ✅ | Mesmos tokens e mesma chave `pta:theme` |
| Assistir a uma transmissão | ✅ | ✅ | O player é a WebView do sistema. (v0.5.3) No celular abre o **Remote Play** (`RemotePlayView.vue`), veja [remote-play.md](remote-play.md) |
| Jogar a transmissão pelo toque ou por manete do celular | ➖ | ✅ | (v0.5.3) Controle virtual com opacidade ajustável, ou manete Bluetooth/USB; menu rápido com perfis de bitrate/latência |
| Transmitir a tela | ✅ (Windows) | ✅ (v0.5.5) | No celular a captura é nativa (Android `MediaProjection` + `MediaCodec`; iOS `ReplayKit`) e entra pelo `stream/ingest.rs`. Veja [mobile-host.md](mobile-host.md) |
| Mouse do PC tocando a tela do celular | ➖ | ✅ Android (v0.5.5) | Serviço de Acessibilidade que só executa gestos; o iOS não permite |
| Hub de controles (outros celulares como P2 a P4) | ✅ (ViGEmBus) | ✅ (v0.5.5) | No celular os botões viram toques na tela do Host (`pad_touch.rs`) ou seguem para o PC |
| Controles virtuais no sistema (ViGEmBus) | ✅ (Windows) | ❌ | O celular usa o backend simulado (`MockBackend`), como Linux/macOS. Os jogos rodam no PC |

## Cofre seguro da identidade

`IdentityService` e o formato do registro não mudaram. Só a implementação de `OsVault` muda por sistema:

- **iOS:** o crate `keyring` (recurso `apple-native`) já fala com o Keychain no iOS, com o mesmo código do macOS. Serviço `org.playtogetheranywhere.app`, conta `local-identity`.
- **Android:** `keyring` 3 não tem Android. O `OsVault` usa `keyring-core` + `android-native-keyring-store`, que guarda o segredo em `SharedPreferences` cifradas com uma chave do **Android Keystore**. O contexto do app (`ndk-context`) é preparado pelo Tauri antes do `setup`. Mesmo serviço e conta.

As regras são as mesmas do PC: a identidade só é criada se não existir, um registro corrompido nunca é sobrescrito e a chave privada nunca sai do backend. Desinstalar o app apaga o cofre do app no Android; no iOS, o Keychain pode sobreviver à desinstalação.

## Deep Links

Configurados em `src-tauri/tauri.conf.json` → `plugins.deep-link.mobile`:

1. **Esquema `pta1:`** (sem servidor). O QR Code do convite já contém `pta1:<base64url>`. Ao ler com a câmera do sistema, o Android e o iOS oferecem abrir o Play Together Anywhere, se estiver instalado. O formato do convite não mudou, então os convites do Desktop funcionam sem alteração.
2. **App Links (Android) / Universal Links (iOS)** em `https://links.playtogetheranywhere.app/join/<base64url>`. Exigem um domínio publicado com os arquivos de verificação:
   - `https://<domínio>/.well-known/assetlinks.json` (Android), com o nome do pacote `org.playtogetheranywhere.app` e o SHA-256 do certificado de assinatura;
   - `https://<domínio>/.well-known/apple-app-site-association` (iOS), com `<TEAM_ID>.org.playtogetheranywhere.app` e o caminho `/join/*`.

   Modelos em [`doc/well-known/`](well-known/). **O domínio `links.playtogetheranywhere.app` é um marcador:** troque-o pelo seu domínio em `tauri.conf.json` e em `INVITE_WEB_HOST` (`src/composables/deepLink.ts`). Sem o domínio publicado, o esquema `pta1:` continua funcionando.

O app aceita o link em qualquer forma (`pta1:…`, `pta1://…`, `https://<domínio>/join/…`), converte para `pta1:…` (`extractInviteLink`) e mostra **"Convite recebido de Nick#ID"** no painel **Entrar na sala de um amigo**. **O app só entra depois que o usuário toca em "Entrar na sala"**: um link aberto por outro app nunca conecta sozinho. A validação (assinatura, prazo, uso único) continua só no backend (`invite.rs`).

## Gerar os projetos nativos e compilar

Pré-requisitos: [guia do Tauri](https://v2.tauri.app/start/prerequisites/#configure-for-mobile-targets).

**Android** (Windows, macOS ou Linux): Android Studio com SDK, NDK e JDK 17; variáveis `ANDROID_HOME`, `NDK_HOME`, `JAVA_HOME`.

```powershell
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
npm run tauri android init        # cria src-tauri/gen/android (uma vez)
npm run tauri android dev         # roda no emulador ou no celular ligado por USB
npm run tauri android build -- --apk          # APK de release (assinado se houver keystore.properties; veja abaixo)
npm run tauri android build -- --apk --debug  # APK de teste (~1 GB), já assinado com a chave de debug
```

O `--` é necessário: sem ele o npm não repassa o `--apk` para o Tauri. No PowerShell com scripts bloqueados, use `npm.cmd`.

Onde os arquivos saem (`src-tauri/gen/android/app/build/outputs/`, fora do Git):

| Comando | Arquivo |
| --- | --- |
| `android build -- --apk` | `apk/universal/release/app-universal-release.apk` (`-unsigned` sem chave) |
| `android build -- --apk --split-per-abi --target aarch64` | `apk/arm64/release/app-arm64-release.apk` |
| `android build -- --apk --debug` | `apk/universal/debug/app-universal-debug.apk` |
| `android build -- --aab` (Google Play) | `bundle/universalRelease/app-universal-release.aab` |

### APK de release leve e assinado (v0.5.6)

Use o script, na raiz do projeto:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-apk.ps1                 # arm64-v8a + armeabi-v7a
powershell -ExecutionPolicy Bypass -File scripts\build-apk.ps1 -Targets aarch64 # só 64 bits
```

Ele roda `tauri android build --apk --split-per-abi --target <alvos>`, assina e copia para `release\v<versão>\android\Play-Together-Anywhere_<versão>_<abi>.apk`, com `SHA256SUMS.txt`.

**Por que o APK antigo tinha ~1 GB:** era o de depuração (`--debug`). Ele leva os símbolos de depuração do Rust (`keepDebugSymbols` no `build.gradle.kts`), não tem otimização e traz as 4 arquiteturas (arm64, arm, x86, x86_64) num arquivo só. O de release é compilado com `lto`, `opt-level` e `strip` do `[profile.release]` (`src-tauri/Cargo.toml`), e o `--split-per-abi` faz um APK por arquitetura: o aparelho baixa só o código do processador dele.

**R8 desligado no release (v0.5.7).** O APK de release da v0.5.6 saiu com o R8 ligado (`optimization { enable = true }`) e, num tablet de 32 bits, o app fechava ao abrir o leitor de QR Code (modo controle e convite da LAN). O R8 renomeia e remove classes que nenhum código chama direto, e aqui três coisas dependem disso: os plugins do Tauri são carregados por reflexão, os argumentos dos comandos passam por Jackson (precisa do atributo `Signature` e dos campos) e a ponte com o Rust é JNI por nome. Não houve `logcat` para confirmar a exceção; ver [historico.md](historico.md#v057-correção-do-apk-de-release-leitor-de-qr-code-fechava-o-app-e-wi-fi-sem-economia-ao-assistir). Por isso o `build.gradle.kts` agora usa `enable = false` no release, e o `proguard-rules.pro` guarda as regras para religar. Antes de religar, rode o release num aparelho e teste: leitor de QR Code (modo controle e convite), Remote Play, transmitir a tela e o mouse do PC no celular. Com o R8 desligado, o APK `arm64-v8a` tem 28,5 MB (era 23,2 MB) e o `armeabi-v7a` 22,5 MB (era 17,2 MB), medidos na v0.5.7 e na v0.5.8.

**Assinatura.** O `app/build.gradle.kts` lê `src-tauri/gen/android/keystore.properties` (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`) e assina o release com essa chave. O arquivo e a chave (`*.jks`) ficam fora do Git (`.gitignore`). Na primeira execução, o script cria a chave em `%USERPROFILE%\.android-keys\play-together-anywhere.jks` com o `keytool` (a senha vai por variável de ambiente, não pela linha de comando) e escreve o `keystore.properties`. Sem esse arquivo, o release continua saindo sem assinatura (`app-*-release-unsigned.apk`), como antes, e o Android não o instala.

Guarde a chave e a senha: uma versão nova só instala por cima da anterior se a assinatura for a mesma. Trocar de chave (ou passar de um APK de depuração para o de release) exige desinstalar o app antes, o que apaga a identidade guardada no aparelho.

**Ícone do app:** os `mipmap-*/ic_launcher*.png` de `src-tauri/gen/android/app/src/main/res/` e os ícones do iOS em `src-tauri/icons/ios/` vêm de `npm run tauri icon src-tauri/icons/source/app-icon.png`. Depois de rodar esse comando, apague `mipmap-anydpi-v26/` e `values/ic_launcher_background.xml` que ele cria no Android: com eles, o Android desenha o ícone adaptativo com fundo branco por cima do PNG.

Depois do `android init`, adicione ao `src-tauri/gen/android/app/src/main/AndroidManifest.xml` as permissões que a descoberta na LAN usa (o broadcast UDP da porta 47810):

```xml
<uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" />
<uses-permission android:name="android.permission.ACCESS_WIFI_STATE" />
<uses-permission android:name="android.permission.CHANGE_WIFI_MULTICAST_STATE" />
```

A permissão da câmera e os filtros de intent dos Deep Links são adicionados pelos plugins e pelo `tauri.conf.json`.

**iOS** (só no macOS, com Xcode):

```bash
rustup target add aarch64-apple-ios x86_64-apple-ios aarch64-apple-ios-sim
npm run tauri ios init
npm run tauri ios dev
npm run tauri ios build
```

O `.ipa` sai em `src-tauri/gen/apple/build/arm64/` (fora do Git). Assinar e instalar exige uma conta de desenvolvedor Apple configurada no Xcode.

`src-tauri/Info.ios.plist` já traz os textos de permissão da câmera e da rede local. Para a descoberta por broadcast UDP no iOS, a Apple exige o entitlement `com.apple.developer.networking.multicast`, que precisa ser pedido à Apple. Sem ele, a conexão pela Internet (WebRTC) continua funcionando.

A pasta `src-tauri/gen/android` e `src-tauri/gen/apple` são versionadas (só `src-tauri/gen/schemas` fica no `.gitignore`), como o Tauri recomenda.

## Verificação

Feita nesta versão, no Windows:

- `npm run build` (vue-tsc + Vite): sem erros.
- Testes JS (`tests/*.test.mjs`), incluindo os novos `deep-link.test.mjs` e `platform.test.mjs` (9 de 9). `controller-ui.test.mjs`: 39 de 39, tanto no código desta versão quanto na v0.4.4. Uma primeira execução teve um teste estourando o tempo ("REPRODUÇÃO: com giroscópio…") enquanto o `cargo test` compilava ao mesmo tempo; sem a máquina carregada ele passa. Esta versão não muda a página do controle de celular (`src-tauri/controller/`).
- `cargo test` do backend no Windows (Desktop): 118 passaram, 0 falharam, 1 ignorado (o teste de ponta a ponta, ignorado por padrão).

Não feito aqui: compilar e rodar no Android e no iOS. A máquina de desenvolvimento não tem o Android SDK/NDK, e o iOS exige macOS. Os passos acima são o roteiro para isso.
