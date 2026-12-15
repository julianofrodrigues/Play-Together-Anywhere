# Broadcast Upload Extension (iOS), v0.5.5

Captura a tela e o som do app (ReplayKit) e entrega ao Play Together Anywhere, que transmite por
WebRTC. Os arquivos desta pasta são o **código-fonte da extensão**. O projeto Xcode do iOS só existe
depois de `npm run tauri ios init` (precisa de macOS), então a extensão é adicionada uma vez, à mão:

1. `npm run tauri ios init`, depois abra `src-tauri/gen/apple/*.xcodeproj` no Xcode.
2. **File > New > Target > Broadcast Upload Extension**. Nome: `PtaBroadcast`. Bundle ID:
   `org.playtogetheranywhere.app.broadcast`. Desmarque "Include UI Extension".
3. Troque o `SampleHandler.swift` criado pelo desta pasta e o `Info.plist` pelo desta pasta.
4. Nos **dois** alvos (app e extensão): **Signing & Capabilities > + Capability > App Groups** e crie
   `group.org.playtogetheranywhere.app`. É por ele que o app passa a porta e o token à extensão.
5. Compile e rode no aparelho (a extensão não roda no simulador).

## Como funciona

1. O app pede ao Rust a porta e o token do canal local (`capture_endpoint`, `stream/ingest.rs`) e
   os grava no App Group (`ControllerPlugin.capture`).
2. O app abre o seletor do sistema (`RPSystemBroadcastPickerView`) com esta extensão escolhida. O
   usuário toca em **Iniciar transmissão** (o iOS não deixa o app iniciar sozinho).
3. A extensão conecta em `127.0.0.1:<porta>`, manda o token e passa a mandar vídeo H.264 (Annex B) e
   PCM. O Rust confere o token (qualquer app do aparelho consegue abrir uma conexão em 127.0.0.1)
   e manda a mídia pelo mesmo WebRTC do Desktop.
4. O Rust devolve pelo mesmo soquete a taxa de vídeo e os pedidos de quadro-chave. Quando a
   transmissão acaba, a extensão encerra a captura do sistema.

## Limites do iOS

- O ReplayKit só captura o **som do app em execução** (`audioApp`), não o som interno do sistema.
  Jogos de outros apps normalmente entram, mas isto depende do app.
- O iOS **não tem API para tocar a tela**: o mouse do PC não controla um iPhone transmitido (no
  Android, sim, pelo serviço de Acessibilidade).
- A extensão tem limite de memória (cerca de 50 MB): por isso ela não carrega WebRTC.
- Para a transmissão continuar com o app em segundo plano, o app precisa estar ativo (o canal local
  é do app). Mantenha o Play Together Anywhere aberto durante a transmissão.
