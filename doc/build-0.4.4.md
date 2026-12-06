# Build e roteiro de teste da v0.4.4

O que mudou e por quê está em [historico.md](historico.md) (seção v0.4.4). O passo a passo do build é o mesmo da [0.4.3](build-0.4.3.md). A versão já está em 0.4.4 em todos os arquivos.

**Desinstale a versão anterior antes de instalar**, nos dois PCs (Configurações > Aplicativos). Os dados ficam em `%APPDATA%` e não são apagados. Depois de abrir o app, confira o rodapé: ele deve mostrar **v0.4.4**.

**Instale nos dois PCs.** As três mudanças ficam no PC que transmite.

## 1. Fechar o alvo encerra a transmissão (fonte "janela")
- Transmita **a janela** do jogo, com o jogo em tela cheia, e espere o aviso de troca para a tela inteira. Depois feche o jogo.
  - **Esperado:** em menos de 1 s, a transmissão acaba no host e o player fecha no outro PC com o aviso de fim.
- Repita com o jogo em **janela** (sem a troca). **Esperado:** o mesmo.
- Transmita a **tela inteira** e feche o jogo. **Esperado:** a transmissão **continua**, mostrando a área de trabalho.

## 2. Minimizar o alvo
- Com a fonte "janela", minimize o jogo (botão de minimizar, Win+D ou Alt+Tab num jogo em tela cheia).
  - **Esperado:** quem assiste vê tela preta e não ouve som. O host vê o aviso de janela minimizada.
- Restaure o jogo. **Esperado:** imagem e som voltam em menos de 1 s.
- Com o jogo **trocado pela tela inteira**, clique em outra janela sem minimizar o jogo. **Esperado:** também fica preto.
- Com a fonte **tela inteira**, minimizar não muda nada.

## 3. R2 segurado no P1
- No PC que assiste, entre na sala do host e abra a transmissão. No jogo de corrida, segure o R2 por 10 s.
  - **Esperado:** aceleração contínua, sem cortes a cada segundo.
- Repita com outros botões segurados (A, L2) e com uma segunda manete no P2.
- Minimize o player (Esc), espere 2 s e use a manete. **Esperado:** ela volta a controlar o P1 pela sala, como antes.

## Se algo falhar
Mande o `pta.log` dos dois PCs. Ele fica em `%APPDATA%\org.playtogetheranywhere.app\logs\`.
