# Build e roteiro de teste da v0.4.3

O que mudou e por quê está em [historico.md](historico.md#v043-correções-do-teste-em-lan-tela-preta-manete-física-retomada-e-fechamento).

## Antes do build

1. **Confira a versão.** Os três arquivos dizem `0.4.3`: `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json`.
2. **Feche o app** se ele estiver aberto (o `.exe` em uso trava o build).
3. **Rode os testes** na raiz do projeto, num terminal novo:
   ```powershell
   npm.cmd run typecheck
   npm.cmd run test:friend
   npm.cmd run test:stream
   cd src-tauri; cargo test --lib; cd ..
   ```
   Use `npm.cmd` em vez de `npm`. Neste PC o PowerShell bloqueia `npm.ps1` (política de execução).
4. **Opcional:** `npm.cmd run test:controller` abre um Chrome/Edge sem janela e leva cerca de 2 minutos. Ele testa só a página do celular, que não mudou nesta versão. Dois testes de calibração dessa página podem estourar o tempo de 3 s se o PC estiver ocupado (por exemplo, com o cargo compilando ao mesmo tempo). Rode de novo com o PC livre antes de considerar falha.
5. **O primeiro build será mais demorado.** A 0.4.3 liga duas partes novas da biblioteca `windows` (`Win32_System_Diagnostics_Debug` e `Win32_System_Kernel`, para o registro de falhas nativas) e troca `panic = "abort"` por `panic = "unwind"`. Isso recompila tudo uma vez.

## Build

```powershell
npm.cmd run tauri build
```

O instalador sai em `src-tauri\target\release\bundle\` (`msi\` e `nsis\`), e o executável solto sai em `src-tauri\target\release\`.

**Instale nos dois PCs.** As correções da manete ficam no PC que assiste, e as da retomada e da tela preta ficam no PC que transmite.

## Roteiro de teste sugerido

### 1. Tela preta com jogo em tela cheia
- No host, abra o Sonic & SEGA All-Stars Racing em **tela cheia** e transmita escolhendo **a janela do jogo**.
- **Esperado:** em até cerca de 4 s, aparece no host o aviso "Esta janela não entrega imagem… Transmitindo a tela inteira no lugar." e a imagem chega ao outro PC.
- Teste também com o jogo em **janela** ou **sem borda**: deve funcionar desde o início, sem a troca.

### 2. Manetes físicas no PC que assiste
- Ligue a 8BitDo e a GameSir T3 no PC que assiste e abra a transmissão.
- Deixe os analógicos soltos por 1 minuto: o personagem **não** deve andar.
- No host, o P1 e o P2 devem mostrar "física" o tempo todo, sem alternar para "toque".
- Tire e ponha o cabo de uma manete: ela deve voltar à **mesma** posição (P1 continua P1).

### 3. Retomada
- Transmita a **tela inteira**. No host, abra e feche um jogo em tela cheia (ou bloqueie a tela com Win+L e desbloqueie em menos de 1 minuto). **Esperado:** a transmissão não acaba, e a imagem volta sozinha.
- No PC que assiste, desligue o cabo de rede ou o Wi-Fi por cerca de 10 s e religue. **Esperado:** o player tenta reconectar sozinho ("Reconectando (1/5)…"). Se a sessão da sala tiver caído e você reconectar na sala, a transmissão abre sozinha.
- O que **deve** encerrar: o host clicar em **Parar**, fechar a **janela** transmitida (com fonte "janela") ou fechar o app.

### 4. Fechamento sem aviso
- O registro fica em `%APPDATA%\org.playtogetheranywhere.app\logs\pta.log`. Para abrir, cole esse caminho na barra do Explorador de Arquivos.
- Se o app fechar sozinho, **abra o app de novo** antes de olhar o log. Na abertura ele grava "ATENÇÃO: a execução anterior … não terminou normalmente". As linhas logo acima desse aviso mostram a causa (`PANIC` ou `FALHA NATIVA`), se ela foi capturada.
- Me mande o `pta.log` (e o `pta.log.old`, se existir) dos **dois** PCs.
