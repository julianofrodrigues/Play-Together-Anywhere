# TV na mesma rede (v0.6.0)

O PC (ou o celular que transmite) manda a transmissão para o navegador de uma TV na mesma rede. Não usa Miracast, não precisa de app na TV e funciona com TVs novas e antigas: a página escolhe sozinha a melhor rota que o navegador da TV aguenta.

## Como usar

1. Ligue a TV e o PC na mesma rede. De preferência, o PC no cabo e a TV no cabo ou no Wi-Fi de 5 GHz.
2. No PC, abra o painel **📺 TV**. Ele mostra o endereço, por exemplo `http://192.168.0.10:47800/tv`.
3. Na TV, abra o navegador (na LG, o app **Navegador da Web**) e digite esse endereço.
4. A TV mostra um **código de 4 dígitos**. No PC aparece o cartão **"TV LG quer assistir"** com o mesmo código. Se for igual, clique em **Aceitar**.
5. No PC, clique em **📺 Transmitir**, escolha a janela (ou a tela inteira) e marque a TV em **2. Para quem**. Pode ser só a TV, sem nenhum amigo.
   - Se você já estiver transmitindo quando aceitar a TV, ela entra na transmissão sozinha.
6. Na TV, aperte **OK** em **🔊 Ativar som** (os navegadores só tocam som depois de um clique) e em **⛶ Tela cheia**.

Para desconectar, clique em **Desconectar** no painel **📺 TV**. Para voltar depois, a TV precisa pedir de novo.

## Rotas

| Rota | Quando | Imagem e som | Atraso esperado na rede local |
| --- | --- | --- | --- |
| **WebRTC** | O navegador tem `RTCPeerConnection` e H.264 | H.264 + Opus estéreo, criptografado (DTLS-SRTP) | 50 a 150 ms |
| **Compatível (MSE)** | Sem WebRTC, ou o WebRTC conectou mas não mostrou imagem em 8 s, ou caiu 3 vezes | H.264 + AAC em fMP4 pelo WebSocket da página | 200 a 500 ms |

- A página testa o que o navegador tem (`chooseRoute` em `src-tauri/tv/tv.js`) e avisa o PC na primeira mensagem.
- Se a rota WebRTC falhar, a página manda `{"type":"route","route":"mse"}` e o PC reconecta a TV pela rota compatível, sem novo pedido.
- Para forçar uma rota: `http://<ip>:47800/tv?modo=webrtc` ou `?modo=mse`.
- Navegadores sem WebRTC **e** sem Media Source não conseguem mostrar a transmissão. A página diz isso na tela. A saída é um aparelho ligado à TV (Chromecast com Google TV, Fire TV, console) com um navegador mais novo.
- Não há rota HLS: ela teria 2 a 6 s de atraso, o que não serve para jogar.

### Rota compatível (MSE) em detalhe

- **Imagem:** é a mesma já codificada para os amigos (`Taps::video` em `stream/media.rs`). O `fmp4.rs` só troca o empacotamento: Annex B vira tamanho + NAL, o SPS e o PPS vão para o `avcC` do segmento de inicialização, e cada quadro vira um fragmento `moof` + `mdat`.
- **Som:** o MSE de muitas TVs não aceita Opus em MP4. Cada TV nessa rota ganha um codificador AAC-LC do Windows (`aac_win.rs`, 160 kbit/s, 48 kHz estéreo), aberto só enquanto ela assiste. No celular como transmissor não há AAC: a TV pela rota MSE recebe só a imagem (pela rota WebRTC o som vai normalmente).
- **Fila:** acima de 5 MB esperando envio no WebSocket (`MSE_QUEUE_LIMIT`), os quadros são descartados até o próximo quadro-chave, que é pedido na hora. O atraso não cresce sem limite.
- **"Ao vivo":** a página mantém o vídeo perto do fim do buffer. Com mais de 1 s de atraso ela pula para o fim, e com mais de 0,3 s acelera para 1,1x (`liveEdge`). O que já passou é tirado do buffer a cada 2 s (as TVs têm pouca memória para vídeo).
- **Resolução nova** (janela redimensionada): o PC manda um `mseInit` novo e a página recria o `MediaSource`.

## Segurança

A página é pública na rede local, como a do controle. A transmissão não é.

| Regra | Onde |
| --- | --- |
| O WebSocket `/tv/ws` só aceita endereços da rede local ou do próprio PC (um endereço público com porta aberta no roteador é recusado com 403) | `server.rs`, `tv_upgrade` |
| A origem do WebSocket precisa ser a própria página (`Origin` igual ao `Host`) | `server.rs`, `same_origin` |
| Cada pedido mostra um código aleatório de 4 dígitos na TV e no PC. A TV só vira destino depois de **Aceitar** no PC | `tv.rs` |
| No máximo 3 pedidos esperando, 1 por endereço. Cada pedido expira em 2 min. Sem "hello" em 10 s, a conexão fecha | `tv.rs`, `MAX_PENDING`, `PENDING_TTL`, `HELLO_TIMEOUT` |
| No máximo 4 TVs aprovadas ao mesmo tempo, e elas contam no limite de 8 destinos da transmissão | `tv.rs`, `MAX_TVS`; `stream/mod.rs`, `MAX_VIEWERS` |
| A TV **só assiste**: as ofertas e os "parar transmissão" que ela mandar são descartados, o canal de manetes dela não chega ao Hub e o mouse dela nunca toca a tela do celular | `stream/mod.rs` (`on_message`, `on_pointer`), `sender.rs` (`InputRouter::disabled`) |
| O nome mostrado no PC vem do navegador da TV e é limpo (sem caracteres de controle, sem `#`, até 24 caracteres) | `tv.rs`, `clean_name` |
| Retomada: a TV aprovada recebe um token aleatório de 256 bits, guardado só no `sessionStorage` da página. Se a conexão cair, ele vale por 10 min para voltar sem novo pedido, uma sessão por vez. O PC guarda só o SHA-256 dele e compara sem atalho de tempo. **Desconectar** apaga o token | `tv.rs`, `RESUME_TTL` |
| A página tem CSP sem script inline: `script-src 'self'`, `media-src 'self' blob:`, `connect-src` só para o próprio PC. Sem recursos externos | `server.rs`, `tv_page`; `tests/tv-page.test.mjs` |
| Mensagens da TV: no máximo 80 KB (a resposta SDP cabe com folga). Uma TV aprovada manda no máximo 10 por segundo (o resto é descartado: cada `streamJoin` cria uma conexão nova). Uma TV esperando aprovação que manda mais de 20 mensagens é desconectada | `tv.rs`, `MAX_TV_MESSAGE`, `MAX_TV_MESSAGES_PER_SECOND`, `MAX_PENDING_MESSAGES` |

**O que fica descoberto:** na rota MSE, a imagem e o som vão **sem criptografia** pela rede local (HTTP e WebSocket simples, como a página do controle). Quem estiver na mesma rede e capturar o tráfego pode ver a transmissão. Na rota WebRTC tudo vai criptografado. Use em redes de confiança.

## Protocolo da página (`/tv/ws`)

Texto JSON, exceto a mídia da rota MSE (binário).

| Sentido | Mensagem | Quando |
| --- | --- | --- |
| TV → PC | `{"type":"hello","name":"TV LG","route":"webrtc","resume":"<64 hex>"}` | Primeira mensagem. `resume` é opcional |
| PC → TV | `{"type":"code","code":"4821"}` | Pedido criado; esperando o PC |
| PC → TV | `{"type":"approved","resume":"<64 hex>","name":"TV LG"}` | Aceita (ou retomada) |
| PC → TV | `{"type":"rejected","reason":"…"}` | Recusada, expirou ou pedidos demais |
| PC → TV | `{"type":"kicked"}` | O PC desconectou a TV |
| PC → TV | `{"type":"streamOffer","sid":1,"sdp":"…"}` | Rota WebRTC: oferta (a mesma mensagem dos amigos) |
| TV → PC | `{"type":"streamAnswer","sid":1,"sdp":"…"}` / `streamLeave` / `streamJoin` | Rota WebRTC: resposta, sair, pedir oferta nova |
| PC → TV | `{"type":"mseInit","codec":"avc1.42E01F","audio":true,"width":1920,"height":1080}` + binário (segmento de inicialização) | Rota MSE: começo, ou resolução nova |
| PC → TV | binário (`moof` + `mdat`) | Rota MSE: cada quadro de vídeo e cada quadro AAC |
| PC → TV | `{"type":"streamStop","sid":1,"reason":""}` | A transmissão acabou |
| TV → PC | `{"type":"route","route":"mse"}` | A TV trocou de rota |

## Compatibilidade

- A página é ES5 (sem `let`, `const`, arrow functions nem template strings), para abrir em navegadores de TV antigos (webOS 3, Tizen 2). Um teste garante isso (`tests/tv-page.test.mjs`).
- As cores têm valor fixo antes da variável CSS, para navegadores sem variáveis CSS.
- **TV LG 2026 (webOS recente):** o navegador é baseado em Chromium e deve usar a rota WebRTC. Isto é uma expectativa pela versão do navegador, não foi medido numa TV.

## O que foi e o que não foi testado

- **Testado no PC** (`cargo test`): o empacotador fMP4 (caixas lidas de volta, deslocamentos, SPS de 720p, 1080p com recorte e High), o codificador AAC do Windows (1 s de senoide), a rota MSE de ponta a ponta até o WebSocket (início só no quadro-chave, descarte com fila cheia e pedido de quadro-chave), o fluxo completo da página com o servidor real (pedido, código, aceitar, a TV na lista, queda e retomada com o token, desconectar apaga o token, recusa, origem estranha, conexão sem "hello"), e as regras da TV dentro da transmissão (não transmite, não encerra, não manda manete, não toca a tela). As funções da página rodam no Node (`npm run test:tv`).
- **Não testado:** a página num navegador de TV de verdade, a imagem chegando à TV pelas duas rotas e o atraso real. Roteiro para conferir na TV: [historico.md](historico.md#v060-som-só-da-janela-sem-o-discord-e-a-tv-pelo-navegador).
