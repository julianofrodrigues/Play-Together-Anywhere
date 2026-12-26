# Documentação

Documentação técnica do Play Together Anywhere (versão atual: v0.6.0).

| Documento | Conteúdo |
| --- | --- |
| [som.md](som.md) | (v0.6.0) Som da transmissão: só a janela, outro app, o PC sem alguns apps (Discord), o PC inteiro; process loopback do Windows; apps de conversa fora do som no Android |
| [tv.md](tv.md) | (v0.6.0) TV na mesma rede pelo navegador: página `/tv`, rotas WebRTC e MSE (fMP4 + AAC), aprovação com código, segurança, protocolo e o que foi testado |
| [mobile-host.md](mobile-host.md) | (v0.5.5) Celular Host: captura de tela e som (MediaProjection/ReplayKit), mouse do PC como dedo, Hub Multi-Controles, qualidade LAN/Internet, o que foi e não foi testado |
| [arquitetura.md](arquitetura.md) | Estrutura de pastas, camadas, comandos e eventos Tauri, servidor local, transmissão de tela |
| [controles.md](controles.md) | Controles de celular: pareamento, slots, retomada, (v0.5.6) modo controle direto no app, controle virtual e segurança |
| [protocolo.md](protocolo.md) | WebSocket, pacote binário de 16 bytes, mensagens JSON, o convite de amigo assinado (LAN e Internet P2P) e as mensagens da transmissão de tela |
| [identidade.md](identidade.md) | Como Nick#ID e as chaves são gerados, guardados, protegidos e usados para assinar |
| [temas.md](temas.md) | Design tokens, os dois temas, logotipo e ícone do app, e como adicionar um novo tema |
| [testes.md](testes.md) | Testes existentes, último resultado e o que não é coberto |
| [remote-play.md](remote-play.md) | (v0.5.3) Remote Play no celular: receptor WebRTC, tela cheia, controle virtual com opacidade, manete física, menu rápido, perfis de bitrate/latência, (v0.5.8) diagnóstico de FPS e atraso |
| [controle-adaptativo.md](controle-adaptativo.md) | (v0.5.2) Manete física no celular, controle virtual, prioridade, Foreground Service, Modo OLED |
| [mobile.md](mobile.md) | (v0.5.1) App Android/iOS: paridade com o Desktop, cofre no Keystore/Keychain, Deep Links, QR Code, build, (v0.5.6) APK de release leve e assinado e (v0.5.7) por que o R8 está desligado no release |
| [historico.md](historico.md) | O que foi feito em cada versão, decisões e pendências |
| [build-0.4.3.md](build-0.4.3.md) | Checklist antes do build da 0.4.3 e roteiro de teste das correções |
| [build-0.4.4.md](build-0.4.4.md) | Roteiro de teste da 0.4.4 (fim ao fechar a janela, tela preta ao minimizar, R2 no P1) |

O guia de uso para quem só quer executar o app está no [README da raiz](../README.md).
