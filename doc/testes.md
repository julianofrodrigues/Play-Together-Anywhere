# Testes

## Como rodar

```bash
cd src-tauri
cargo test          # testes do backend
cd ..
npm run test:friend       # pacote de entrada do cliente de amigo (Node 22.18+)
npm run test:stream       # métricas, canal de manetes, repasse dos celulares (v0.5.4) e escolha do som (v0.6.0) (Node 22.18+)
npm run test:tv           # (v0.6.0) página da TV: rota, nome, Opus estéreo, "ao vivo", ES5 e CSP
npm run test:mobile       # Deep Links, plataforma, controle de toque, Remote Play e layout XInput/D-Input (v0.5.4)
npx vue-tsc --noEmit   # verificação de tipos do frontend (também: npm run typecheck)
npm run test:controller   # página do celular num navegador real (Node 22+ e Chrome/Edge/Chromium)
```

Se o navegador não estiver num caminho padrão, defina `CHROME_PATH` com o caminho do executável.

Teste de ponta a ponta da transmissão (precisa de uma sessão do Windows com monitor):

```bash
cd src-tauri
cargo test stream::tests::end_to_end -- --ignored --nocapture
```

## v0.6.0 (som por app, TV pelo navegador)

Comandos novos: `npm run test:tv` (página da TV) e `tests/audio-choice.test.mjs` dentro de `npm run test:stream`.

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` (Windows 10 22H2) | 245 testes: **244 passaram**, 1 ignorado (ponta a ponta), 0 falharam. Os 214 da v0.5.8 continuam passando; 31 novos |
| `npm run test:tv` | 9 de 9: 7 das funções da página e 2 com a página num Chrome headless de verdade (`tests/tv-ui.test.mjs`) |
| `npm run test:stream` (inclui `audio-choice`), `test:friend`, `test:mobile`, `pointer-map` | 17, 11, 26 e 12: todos passaram |
| `npm run test:controller` | Rodado duas vezes. Em cada rodada, 2 testes de tempo do `controller-ui` falharam, e não foram os mesmos (giroscópio e analógico com ruído na primeira; giroscópio e L2/R2 em `buttons[]` na segunda). Nenhum arquivo da página do controle nem desses testes mudou na v0.6.0 (`git diff` vazio). É o mesmo tipo de falha por tempo, com a máquina carregada, já registrado na v0.5.5. Depois da falha, o `node --test` ficou parado e foi encerrado à mão |
| `vue-tsc --noEmit` | Sem erros |
| APKs de release (`scripts\build-apk.ps1 -Targets aarch64,armv7`) | `arm64-v8a` 28,8 MB e `armeabi-v7a` 22,8 MB, assinados (conferidos pelo `apksigner verify`), em `release\v0.6.0\android\` com `SHA256SUMS.txt`. Rust para Android sem erros (só avisos de código do Windows não usado no celular); Kotlin compilou. **Não testados num aparelho** |

| Teste novo | O que garante |
| --- | --- |
| `stream::audio_target::tests::*` | Nomes de app perigosos recusados (caminho, `..`, controle, sem `.exe`, longos); escolha contra a fonte; JSON da interface; processo mais alto de um app com vários processos; laço de pais não trava |
| `stream::audio_win::tests::process_loopback_opens_for_this_process` | O *process loopback* abre (incluindo o próprio processo, incluindo e excluindo outro) e captura 300 ms mantendo o ritmo do silêncio. Foi este teste que achou a corrupção de memória dos parâmetros de ativação na pilha (veja [historico.md](historico.md#bug-encontrado-nos-testes)). Num Windows sem suporte, só registra |
| `stream::audio_win::tests::the_process_snapshot_sees_this_test_and_its_parent_chain` | A foto dos processos encontra o próprio teste pelo nome |
| `stream::aac_win::tests::encodes_a_sine_wave_into_aac_frames` | O AAC do Windows gera ~47 quadros por segundo de som, com tamanho coerente com 160 kbit/s |
| `stream::fmp4::tests::*` | SPS de 720p, 1080p (com recorte) e High lidos certo; Annex B separado com os dois códigos de início; `avcC` e `esds` dentro do segmento de inicialização; `data_offset` do `trun` aponta para o primeiro byte do `mdat` |
| `stream::mse::tests::a_tv_gets_init_then_fragments_and_drops_frames_when_congested` | A TV só começa num quadro-chave (texto `mseInit`, segmento de inicialização, fragmentos); com a fila cheia o quadro é descartado e um quadro-chave é pedido |
| `stream::tests_tv::the_audio_choice_is_checked_against_the_source` | Celular ignora a escolha; tela inteira não tem "só a janela"; nomes ruins recusados antes de consultar o sistema; app fechado recusa a transmissão |
| `stream::tests_tv::a_tv_never_streams_to_us_nor_stops_our_broadcast` | Oferta e "parar" vindos da TV são descartados; o mouse da TV nunca toca a tela do celular, mesmo com a permissão ligada |
| `stream::tests_tv::a_tv_input_channel_never_reaches_the_hub` | As 8 manetes do canal "input" de uma TV não ocupam slot |
| `tv::tests::an_approved_tv_cannot_flood_the_pc` | No máximo 10 mensagens por segundo de uma TV aprovada; a janela seguinte volta a aceitar |
| `tests/tv-ui.test.mjs` | A página num Chrome de verdade: "hello" com a rota WebRTC, código na tela, aprovação (token só no `sessionStorage`), `mseInit` liga o vídeo a um `MediaSource`, dados quaisquer não quebram a página, fim da transmissão, desconexão apaga o token, `?modo=mse` e a recusa com motivo; nenhum erro de script |
| `stream::tests_tv::an_approved_tv_on_the_mse_route_joins_a_running_broadcast` | TV aceita com a transmissão no ar entra sozinha pela rota MSE; a sessão dela caindo a tira da transmissão e da lista |
| `tv::tests::a_tv_asks_is_approved_and_resumes_over_the_real_server` | Com o servidor de verdade: CSP da página; outra origem recusada; pedido com código; a TV só vira destino depois de Aceitar; nome limpo; queda e retomada pelo token sem novo pedido; desconectar avisa a TV e apaga o token; recusa; conexão sem "hello" fechada sem deixar pedido |
| `tv::tests::*` (outros) | Limite de pedidos (3, um por endereço); decisão entregue uma vez; token de retomada de uso único, com prazo e formato conferidos; só o hash do token fica guardado |
| `tests/tv-page.test.mjs` | A página é ES5; rota escolhida pelo que o navegador tem e forçada por `?modo=`; nome pela identificação do navegador; Opus estéreo na resposta sem duplicar; "ao vivo" (pular ou acelerar); tipo do `SourceBuffer`; HTML sem recursos externos nem script inline |
| `tests/audio-choice.test.mjs` | As mesmas regras de nome do Rust; lista digitada; pedido montado; preferências salvas conferidas ao ler; apps de conversa do Android iguais ao `<queries>` do manifesto |

Não coberto por teste automático: o som de um jogo de verdade com o Discord numa chamada, a página num navegador de TV e o atraso real nas duas rotas. Roteiro em [historico.md](historico.md#o-que-falta-confirmar-num-aparelho).

## v0.5.8 (voltar à sala, diagnóstico do Remote Play)

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` (Windows) | 214 testes: **213 passaram**, 1 ignorado (ponta a ponta), 0 falharam. Rodado de novo depois do endurecimento do `on_offer` |
| `node --test tests/stream-metrics.test.mjs tests/remote-play.test.mjs` | 14 de 14 |
| `vue-tsc --noEmit` | Sem erros |
| APKs de release (`scripts\build-apk.ps1`) | `arm64-v8a` 28,5 MB e `armeabi-v7a` 22,5 MB, assinados. Testados no tablet pelo usuário: voltar à sala com o controle da tela funcionando |

| Teste novo | O que garante |
| --- | --- |
| `stream::sender::tests::touches_follow_the_friend_after_leaving_and_rejoining_the_room` | O amigo sai da sala e volta com conexão nova: os toques do Remote Play chegam à conexão nova, no mesmo slot. Fora da sala, um slot provisório; ao voltar, o provisório sai (um jogador só) |
| `stream::tests::an_offer_on_the_new_session_of_the_same_friend_takes_over` | Reconexão rápida no aparelho que assiste: a oferta pela sessão nova do mesmo amigo é aceita e reabre o player; a sessão antiga, ao cair, não apaga a transmissão; outro amigo continua recusado |
| `tests/stream-metrics.test.mjs` (diagnóstico) | FPS que chega e que decodifica por intervalo, tempo de decodificação, quadros descartados e o gargalo (decodificador, tela, rede, ok, sem dados) |
| `tests/remote-play.test.mjs` (perfil 🐢) | Quatro perfis; o 🐢 Aparelho leve pede 8 Mbit/s e até 1280 px, e a tela menor que isso continua mandando |

Não coberto por teste automático: a corrida no PC que transmite (`unregister` convidando a sessão nova), porque exige uma transmissão de verdade (captura e codificador). Coberta por revisão do código; conferir no aparelho.

## v0.5.7 (correção do APK de release)

| Verificação | Resultado |
| --- | --- |
| `npm run build` (vue-tsc + Vite), dentro do `scripts\build-apk.ps1` | Sem erros (122 módulos) |
| Rust para Android (`aarch64`, `armv7`) | Sem erros; só avisos de código não usado no Android (`gamepad.rs`, `convert.rs`, `pacer.rs` etc., que são do Windows) |
| Kotlin (`ControllerPlugin.setStreamWifi`) e empacotamento | Compilou. 2 APKs assinados (assinatura conferida pelo script) em `release\v0.5.7\android\` |
| Tamanho com o R8 desligado | `arm64-v8a` 28,5 MB (era 23,2 MB com R8); `armeabi-v7a` 22,5 MB (era 17,2 MB) |
| Leitor de QR Code e Remote Play no aparelho | **Não testado**: nenhum aparelho ligado por USB (`adb devices` vazio) |

Nenhum código Rust ou TypeScript mudou na v0.5.7, então a suíte da v0.5.6 abaixo continua valendo para eles. O roteiro para o aparelho está em [historico.md](historico.md#o-que-falta-confirmar-num-aparelho-1).

## Último resultado verificado (v0.5.6)

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` (Windows) | 212 testes: **211 passaram**, 1 ignorado (ponta a ponta), 0 falharam. Os 204 da v0.5.5 continuam passando; 7 novos em `pad_link.rs` |
| `npm run build` (vue-tsc + Vite) | Sem erros |
| `node --test tests/pad-link.test.mjs tests/pointer-map.test.mjs` | 15 de 15 |
| Scripts PowerShell (`build-apk.ps1`, `package-release.ps1`) | Sem erros de sintaxe (parser do PowerShell). `package-release.ps1` rodado numa cópia isolada com instaladores falsos de 0.4.4, 0.5.5 e 0.5.6: copiou só os da 0.5.6, removeu a sobra da 0.4.4, manteve outros arquivos e gerou o `SHA256SUMS.txt` |

| Teste novo | O que garante |
| --- | --- |
| `pad_link::tests::controller_mode_works_with_only_the_qr_code` | Ponta a ponta com o servidor real do PC: o app entra **só com o QR Code** (sem identidade, convite ou sala), vira P1 com o nome escolhido, os botões chegam ao controle virtual, a manete física nativa tem prioridade sobre a tela e o **Desconectar** do PC encerra o modo controle |
| `pad_link::tests::an_expired_qr_code_shows_the_pc_message_and_leave_frees_the_slot` | Token vencido mostra a mensagem do PC; nome vazio vira "Controle (app)"; sair libera o slot |
| `pad_link::tests::the_pc_qr_code_is_parsed` | O formato do QR Code do PC é lido (com espaços em volta, outros parâmetros, rede privada e VPN 100.64/10) |
| `pad_link::tests::other_qr_codes_and_internet_addresses_are_refused` | Convite `pta1:`, `https`, sem porta, porta 0 ou grande demais, nome em vez de IP, token curto/não hexadecimal/com lixo, texto gigante e **endereços da Internet** são recusados |
| `pad_link::tests::the_websocket_url_encodes_the_name_and_carries_the_mode` | Nome com espaço, `&` e emoji vai codificado; modo e credencial (token ou retomada) na URL; o pacote neutro leva o bit do modo |
| `pad_link::tests::host_messages_are_read_and_unknown_ones_ignored` | `welcome` com `padError`/`mode`/`reason` é lido; tipos desconhecidos são ignorados; aviso de XInput cheio liga e desliga o D-Input forçado |
| `pad_link::tests::invalid_packets_are_rejected_and_nothing_is_sent_without_a_session` | Pacote fora do formato é recusado; sem sessão, nada é enviado e a manete física não toma a prioridade; QR Code errado não muda o estado |
| `tests/pad-link.test.mjs` (3) | Separação QR Code do controle / convite / outro, mensagens de orientação e conversão do status para a tela de controle |

Build do Android (`tauri android build --apk --split-per-abi --target aarch64`, sem chave): o Rust de release compilou para `aarch64` em 6 min 17 s, sem aviso no código novo, e o Gradle passou da compilação Java. A etapa final (R8 e empacotamento) não terminou: a máquina, com 8 GB de RAM e processos de builds anteriores abertos, parou de aceitar comandos. Por isso o tamanho do APK por arquitetura ainda não foi medido, e a suíte Node completa e o instalador NSIS com o hook novo não foram gerados nesta rodada.

Não coberto automaticamente: Kotlin (trava de Wi-Fi e duração do traço) roda só no aparelho; o atraso real do mouse e as quedas precisam ser conferidos no tablet. O hook do instalador NSIS só é exercitado gerando o instalador (`npm run tauri build`).

**Rodada final da v0.5.5 (identidade visual, revisão de segurança e documentação):**

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` (Windows) | 205 testes: **204 passaram**, 1 ignorado (ponta a ponta), 0 falharam |
| `node --test tests/` | 145 testes: **142 passaram**, 3 falharam, todos testes de navegador da calibração da manete em `controller-ui.test.mjs` (passos com toques de 80 ms). A página do controle e esse arquivo de testes não mudaram desde o último commit. Numa rodada anterior do mesmo dia, 2 deles falharam na suíte e passaram rodando sozinhos. Na última, havia outras execuções de teste disputando a CPU e o do giroscópio falhou também sozinho |
| `npm run build` (vue-tsc + Vite) | Sem erros |
| `npm audit` | 0 vulnerabilidades |
| Segurança do repositório | Nenhum arquivo sensível versionado (chaves, `.env`, keystores, `local.properties`, APK/IPA). Nenhuma chave privada, token ou senha literal no código. 17 caminhos sensíveis de exemplo conferidos com `git check-ignore`, todos ignorados. CSP e permissões (`default.json`, `mobile.json`) sem mudança |
| `cargo audit` | Não rodado: o `cargo-audit` não está instalado nesta máquina |

**Rodada anterior da v0.5.5:**

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` (Windows) | 160 testes: **159 passaram**, 1 ignorado (ponta a ponta). Antes da v0.5.5: 150 passavam. Os novos estão abaixo. Sem avisos de compilação |
| `node --test` (sem o navegador) | **94 testes, 94 passaram** |
| `node --test tests/controller-ui.test.mjs` | **39 de 39** (página web num navegador real, com o `controller.js` novo) |
| `npx vue-tsc --noEmit` | Sem erros |

| Teste novo | O que garante |
| --- | --- |
| `controllers::tests::fourth_player_becomes_ds4_when_xinput_is_full` | **Reprodução do "4º jogador só assiste":** com 3 posições XInput livres (PC com uma manete física), o 4º slot recebe um DS4 com aviso, mantém o modo pedido e recebe os comandos |
| `controllers::tests::four_players_stay_xinput_when_there_is_room` | Sem o XInput cheio, os 4 slots continuam Xbox 360 e sem aviso (nada muda para quem já funcionava) |
| `controllers::tests::ds4_fallback_retries_xinput_after_a_slot_frees_up` | Quando uma posição libera, mover o jogador tenta o XInput de novo e o aviso some |
| `controllers::tests::old_driver_without_index_never_demotes_a_visible_pad` | Com um ViGEmBus que não informa a posição, 4 jogadores em 4 posições continuam Xbox 360 (a decisão usa o XInput cheio antes de criar) |
| `controllers::tests::welcome_tells_the_fourth_player_to_open_in_dinput` | **Abertura direta em D-Input:** o 4º recebe `mode: "dinput"` e `reason: "xinputFull"` no `welcome`; os outros entram em XInput sem motivo; sem motivo, `reason` nem aparece no JSON |
| `controllers::tests::asking_for_xinput_while_full_keeps_ds4_and_restores_when_free` | Trocar à mão para XInput com o XInput cheio mantém o DS4 e repete o aviso; com vaga, volta ao XInput com `xinputRestored` |
| `controllers::tests::relay_clears_and_restores_the_forced_dinput` | Repassado, o D-Input forçado sai (`xinputRestored`); ao fim do repasse, volta (`xinputFull`) |
| `controllers::tests::fourth_player_becomes_ds4_when_xinput_is_full` (ampliado) | O modo do 4º passa a ser D-Input; pacotes XInput de um cliente que não entende o aviso não recriam o DS4 nem geram mensagens |
| `friend::tests::host_mode_notices_drive_the_app_layout` | O status da sala no app liga `forcedDinput` com `xinputFull`, desliga com `xinputRestored`, conta os avisos (`modeNotice`) e ignora motivos desconhecidos |
| `auth::tests::messages_roundtrip_as_json` (ampliado) | O `welcome` do hub com `mode`/`reason` é lido pelo cliente do app |
| `stream::sender::tests::four_viewers_of_different_origins_all_get_to_play` | 4 amigos (3 na sala, 1 só pela transmissão, LAN e Internet) recebem slot e comandos: a lógica de slots não era a causa |

Tema Claro do app: conferido compilando o `<style scoped>` de `TouchController.vue` e `ControllerView.vue` com o `@vue/compiler-sfc` do projeto. Os seletores saem como `html[data-theme="light-xbox360"] .touch-pad[data-layout="dinput"][data-v-…]` e `html[…] .pad-view[data-layout="dinput"][data-v-…]` (antes: só `html[data-theme="light-xbox360"]`).

Não coberto: o limite real do XInput com o ViGEmBus e uma manete física (os testes usam o `MockBackend` com `xinput_limit`), a página web e o app reais abrindo em D-Input, e a aparência no aparelho. Para conferir no PC que transmite: com 4 jogadores de fora e a manete do PC ligada, o card do 4º mostra "D-Input (PS4)" e o aviso, e o jogo (com suporte a controle de PlayStation) passa a responder a ele.

## Resultado da v0.5.4 (referência)

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` (Windows) | 151 testes: **150 passaram**, 1 ignorado (ponta a ponta). Antes das mudanças: 126 passavam. Novos abaixo |
| `cargo test --lib end_to_end -- --ignored` | **Passou**: captura real da tela (1920×1080), Intel Quick Sync, caixa de 1 quadro, conversão em várias threads e dois receptores WebRTC recebendo vídeo e som, cada um com a própria manete. Tudo chegou em 1,7 s |
| `node --test` (sem o navegador) | **94 testes, 94 passaram** (`friend-packet`, `friend-packet-043`, `deep-link`, `platform`, `touch-pad`, `remote-play`, `pad-layout`, `stream-metrics`, `relay`, `gamepad-map`) |
| `node --test tests/controller-ui.test.mjs` | 35 de 39 nesta rodada (antes: 38 de 39). As falhas mudam a cada rodada (tempo esgotado em calibração e "Agora solte."). A página do controle, o `tokens.css` e o teste **não mudaram** nesta versão (`git diff` vazio nesses arquivos): é a sensibilidade a tempo desta máquina já registrada na v0.5.3 |
| `npx vue-tsc --noEmit` | Sem erros |
| `cargo clippy --lib` | Só os avisos anteriores à v0.5.4; os dois avisos de código novo (métodos usados só nos testes) foram resolvidos |

### Testes novos da v0.5.4 (segurança primeiro)

| Teste | O que garante |
| --- | --- |
| `controllers::tests::relay_forwards_only_locally_paired_phones_and_frees_their_virtual_pads` | **Isolamento:** só celulares pareados por QR/código vão para a transmissão; um amigo (Nick#ID) ou uma manete de transmissão continua no controle local e nunca é repassado. Desligar devolve os controles e solta tudo do outro lado |
| `controllers::tests::relayed_packets_are_sanitized_and_leaving_releases_the_remote_slot` | Flags e botões desconhecidos são zerados antes do repasse; pacote inválido não sai; o celular saindo manda "soltar tudo"; quem entra com o repasse ligado não ganha controle local |
| `controllers::tests::relayed_mode_switch_creates_no_local_pad_until_relay_ends` | Trocar XInput/D-Input com o repasse ligado não cria controles virtuais locais |
| `controllers::tests::moving_with_relay_releases_only_relayed_positions_in_their_mode` | Mover com o repasse ligado solta só a posição antiga do celular repassado, no modo dele; mover um amigo não cria jogador fantasma do outro lado |
| `stream::sender::tests::relayed_phones_of_the_viewer_get_their_own_slots` | Manetes 4 a 7 ganham slots próprios; a sala continua com 4 jogadores no total; fechar libera tudo |
| `stream::sender::tests::malformed_messages_are_ignored` (ampliado) | Manete 8 e 255 não ocupam slot |
| `stream::sender::tests::max_width_requests_are_clamped_and_garbage_ignored` | `maxWidth` limitado a 640-7680; texto, número negativo e o pedido inexistente `congestion` são ignorados (a taxa automática não pode ser forjada por texto) |
| `stream::sender::tests::slot_names_keep_the_suffix_even_with_long_nicks` | O nome do slot repassado nunca perde o "📱N" |
| `stream::tests::automatic_caps_and_requested_widths_are_shared_and_go_away_when_viewers_leave` | Taxa automática e largura: o menor vale para todos, geração antiga ignorada, valor absurdo limitado, nunca acima da rota, some quando o amigo sai |
| `invite::tests::long_invites_still_get_a_qr_code_and_keep_the_full_link` | Regressão do QR Code: convite longo ganha QR Code (comprimido ou só LAN) e o link copiado continua o mesmo |
| `invite::tests::compressed_offers_are_validated` | **Convite:** base64 e DEFLATE inválidos, oferta em dobro (`o` + `z`), texto que não é UTF-8 e "bomba de compressão" (2 MB comprimidos) são recusados |
| `native_pad::tests::dinput_layout_sets_only_the_mode_flag` | D-Input na manete nativa liga só o bit do modo |
| `stream::congestion::tests` (5) | A taxa cai com perda, nunca abaixo de 1,5 Mbit/s, sobe aos poucos até a rota; quadros-chave limitados a um a cada 500 ms sem perder pedidos |
| `stream::mailbox::tests` (3) | O quadro novo substitui o velho; fechar acorda quem espera e recusa novos |
| `stream::convert::tests::parallel_conversion_matches_the_single_thread_result`, `small_frames_stay_on_one_thread` | Conversão em 2 a 7 threads igual à de 1, com faixas desiguais e pitch maior que a largura |
| `stream::media::tests` (3 novos) | Vídeo e som em grupos de mídia separados; largura pedida nunca acima da rota; VBV de poucos quadros |
| `tests/pad-layout.test.mjs` (3) | Bit D-Input sem mexer no resto do pacote; flag física preservada; valor salvo inválido vira XInput; rótulos |
| `tests/relay.test.mjs` (4) | Slot 1-4 → manete 4-7; pacote do evento fora do formato descartado; reenvio a cada 100 ms com sequência por celular; neutro para depois de 3 envios; "soltar tudo" mantém o modo |
| `tests/remote-play.test.mjs`, `tests/stream-metrics.test.mjs` (ampliados) | Largura da tela e pedido `maxWidth`; manete 0 a 7 aceita no canal, 8, negativo e fração recusados |

Não coberto na v0.5.4: aparelhos reais (FPS e atraso no tablet e no notebook, repasse de um celular pelo tablet, lobby e D-Input no Android/iPhone) e o comportamento do VBV curto em NVENC e AMF (o teste de ponta a ponta usou Quick Sync). Sem `npm run build` e sem build final, como pedido.

## Resultado da v0.5.3 (referência)

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` (Windows) | 127 testes: **126 passaram**, 1 ignorado (ponta a ponta com monitor). Antes das mudanças: 123 passaram. Os 3 novos: `stream::sender::tests::control_messages_are_parsed_and_garbage_ignored`, `stream::tests::viewer_bitrate_caps_lower_the_shared_rate_and_go_away_when_they_leave`, `native_pad::tests::forwarding_to_the_ui_is_opt_in_and_serializes_as_expected` |
| `node --test tests/` | **125 testes, 125 passaram** (antes: 119). Novos: 5 em `tests/remote-play.test.mjs` e 1 em `tests/stream-metrics.test.mjs`. Numa rodada anterior, 2 testes de navegador (página do controle do PC, que não mudou, e sensíveis a tempo nesta máquina) falharam; a rodada seguinte passou inteira |
| `npx vue-tsc --noEmit` | Sem erros |
| `cargo clippy --lib` | 8 avisos, todos em código anterior à v0.5.3 (`friend.rs`, `peers.rs`, `rtc.rs`, `controllers.rs`, `capture_win.rs`, `encoder_win.rs`). Nenhum no código novo |
| `npm audit --omit=dev` | 0 vulnerabilidades |

Não coberto na v0.5.3: compilar e rodar o app em Android e iOS (sem SDK/NDK e sem Mac nesta máquina), o código nativo novo (`immersive` em Kotlin e Swift), a tela do Remote Play numa WebView real e uma transmissão PC → celular numa rede real. `npm run build` não foi rodado nesta etapa (pedido do mantenedor); a verificação de tipos cobre o frontend.

## Resultado da v0.4.1 (referência)

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` | 110 testes: 109 passaram, 1 ignorado (ponta a ponta). Os 84 da v0.3.0 continuam passando; 26 novos em `stream/` |
| `cargo build` dos testes | 1 warning (método sem uso), já removido |
| `cargo test stream::tests::end_to_end -- --ignored` | Rodado pelo mantenedor: vídeo (45 KB) e áudio (115 a 127 pacotes) chegaram aos **dois** receptores; falhou na verificação do aviso "Ao vivo", que saía depois do primeiro quadro. Corrigido (`media.rs` e o teste); a rodada depois da correção ainda não foi registrada |
| `npm run test:friend` + `npm run test:stream` | 10 testes, 10 passaram |
| `vue-tsc --noEmit` | Sem erros |

Rodado em Windows. Os testes da transmissão usam o `MockBackend`, canais em memória e, nos testes de codificação e de ponta a ponta, o Media Foundation, a captura e o WASAPI reais desta máquina.

Não coberto na v0.4.1: dois PCs reais (LAN e Internet) com jogos de verdade, a captura de janela num jogo real (o teste de ponta a ponta usa a tela inteira) e o frontend Vue numa janela Tauri real (só tipos). `npm run build` (`vue-tsc` e `vite build`) passou sem erros. `npm run test:controller` não foi rodado de novo (a página do celular não mudou).

### Testes novos da transmissão (26)

| Arquivo | Qtd. | O que garante |
| --- | --- | --- |
| `stream/convert.rs` | 4 | Tamanho par e redução 2x; preto, branco e vermelho em BT.709 faixa limitada (com pitch maior que a largura); média de blocos 2x2; buffer curto recusado sem pânico |
| `stream/pacer.rs` | 4 | Áudio em quadros de 10 ms; silêncio quando nada toca; excesso acima de 100 ms descartado; pausa longa pula em vez de mandar tudo de uma vez |
| `stream/opus.rs` | 2 | Um tom de 440 Hz codifica e decodifica em quadros de 480 amostras sem virar silêncio; tamanho de quadro errado é erro |
| `stream/encoder_win.rs` | 2 | SPS encontrado no fluxo Annex B; **30 quadros reais codificados pelo Media Foundation** (GPU ou software), o primeiro é quadro-chave com SPS |
| `stream/media.rs` | 2 | Um amigo pela Internet baixa a qualidade de todos; JSON da fonte (`monitor` / `window`) igual ao do frontend, e tipo desconhecido recusado |
| `stream/sender.rs` | 4 | Cada manete local ocupa um slot e sai ao fechar; dois amigos com slots separados, um sai e o outro continua; mensagens com tamanho ou manete inválidos não ocupam slot; amigo que já era jogador usa o mesmo slot |
| `stream/wgc_win.rs` | 1 | A lista de janelas nunca inclui o próprio app; ids que não são janela são recusados |
| `stream/tests.rs` | 7 | Oferta de par autorizado, assistir, a oferta vale uma vez, sair, voltar com oferta marcada para abrir sozinha; oferta inválida, grande demais ou de sessão desconhecida recusada; segundo transmissor recebe "ocupado" até você sair da primeira; `streamStop` fecha o player e o fim da sessão limpa tudo; esconder o aviso só depois de sair; começar sem amigos ou com amigo desconectado falha, e `streamJoin` para transmissão inexistente recebe `streamStop`; **ponta a ponta com dois receptores** (ignorado no `cargo test` comum) |
| `tests/stream-metrics.test.mjs` | 5 | Endereços locais e mDNS; modo LAN / Internet / TURN; FPS, RTT e latência por intervalo; Opus estéreo só na linha do Opus; mensagem de 17 bytes |

## Resultado da v0.3.0 (referência)

| Verificação | Resultado |
| --- | --- |
| `cargo test --lib` | 84 testes, 84 passaram (os 45 da v0.2.1 continuam passando; 39 novos) |
| `npm run test:friend` (`tests/friend-packet.test.mjs`) | 5 testes, 5 passaram (Node 26) |
| `vue-tsc --noEmit` | Sem erros |
| `npm run build` (`vue-tsc` e `vite build`) | Sem erros |
| `cargo test --lib` e `cargo check` | Sem warnings |

Rodado em Windows. Os testes de convite usam o `MockBackend` (sem ViGEmBus), canais em memória, o servidor local real, UDP real em `127.0.0.1` e dois pares WebRTC reais no mesmo PC. As verificações da v0.2.1 abaixo (página do celular) não foram afetadas e **não foram rodadas de novo** na v0.3.0.

Não coberto na v0.3.0: conexão WebRTC por STUN real entre redes diferentes (os testes usam só candidatos locais, sem STUN), TURN, e o frontend Vue numa janela Tauri real (só tipos e compilação).

### Testes novos da v0.3.0 (39)

| Arquivo | Qtd. | O que garante |
| --- | --- | --- |
| `auth.rs` | 5 | Assinaturas amarradas ao nonce, à prova do convite e ao Nick#ID; formatos inválidos recusados (inclusive chave em maiúsculas); JSON das mensagens |
| `identity.rs` | +2 | Assinar e verificar (chave e mensagem certas), assinar sem identidade falha |
| `trust.rs` | 4 | Confiança vale só para a mesma chave e nome; persiste e remove; um registro por chave; arquivo corrompido vira `.corrupt`; salas conhecidas |
| `invite.rs` | 3 | Link e resposta ida e volta; expiração; lixo, versão errada, token e host inválidos |
| `rtc.rs` | 4 | Padrões e limpeza de `network.json`; arquivo ausente ou quebrado; oferta, resposta e mensagens nos dois sentidos por um canal de dados WebRTC real; SDP inválido recusado |
| `discovery.rs` | 2 | UDP real: acha só o convite certo, ignora chave diferente e datagramas lixo |
| `peers.rs` | 14 | Fluxo completo aceitar com entrada no controle virtual e slot liberado ao sair; convite de uso único; recusa sem gastar o convite; amigo confiável entra sem cartão e estranho não; assinatura forjada; mensagem copiada (repetição); token errado; JSON inválido ou grande; host falso; pedido duplicado e desistência; sala cheia; descoberta só para convite ativo ou confiável; limite de convites; convite sem Internet |
| `friend.rs` | 5 | **LAN Direta ponta a ponta** (descoberta UDP, WebSocket `/peer`, cartão, entrada, reconexão de confiável); recusa mostra o motivo; **Internet P2P ponta a ponta** (sem resposta na descoberta, código de resposta, WebRTC real, entrada pelo canal de dados); erro claro sem LAN e sem oferta; links inválidos e falta de identidade |

O teste de Internet P2P usa dois pares no mesmo PC sem servidores STUN. Ele prova a troca de ofertas e respostas, o diálogo assinado e o repasse da entrada pelo WebRTC. Ele não prova que a conexão atravessa NATs reais.

## Resultado da v0.2.1 (referência)

| Verificação | Resultado |
| --- | --- |
| `cargo test` | 45 testes, 45 passaram (os 22 da v0.2.0 continuam passando) |
| `npm run test:controller`: unidade (`gamepad-map.test.mjs`) | 51 testes, 51 passaram |
| `npm run test:controller`: navegador (`controller-ui.test.mjs`) | 39 testes, 39 passaram (Chrome headless no Windows) |
| `cargo build` | Sem warnings |
| `vue-tsc --noEmit` | Sem erros |
| `vite build` | Sem erros |
| `node --check src-tauri/controller/controller.js` | Sem erros de sintaxe |

Rodado em Windows. Os testes do Hub e do servidor usam o `MockBackend`, então não precisam do ViGEmBus.

## Testes do backend (45)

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

### `server.rs` (11)

| Teste | O que garante |
| --- | --- |
| `packet_limiter_caps_and_never_loses_the_last_state` | **Segurança:** 120 pacotes por janela; acima disso só o mais recente fica guardado, é aplicado quando a janela vira, e um pacote novo o torna obsoleto |
| `websocket_flood_is_capped_and_keeps_final_state` | **Segurança:** 600 pacotes seguidos por WebSocket real: no máximo 120 chegam ao controle no primeiro segundo, e o último (botão solto) é aplicado depois. Nenhum botão fica preso |

Os 9 anteriores:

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

## Normalização de manetes (51, no Node)

Arquivo: `tests/gamepad-map.test.mjs`. Carrega `src-tauri/controller/gamepad-map.js` num contexto isolado (`node:vm`), sem navegador.

Captura ampla, Select/Start e diagnóstico (10 testes novos; 1 teste anterior teve o limiar ajustado de 0,35 para 0,15):

| Grupo | O que garante |
| --- | --- |
| Gatilhos | Botão com `pressed`, com `touched` ou com valor > 0,15 é capturado (0,1 não). Toque leve num analógico (0,3) é recusado com aviso, sem virar vínculo. Gatilho em eixo que não chega ao fim (0,9) e solta em -1 a partir do 0 do Chrome. Gatilho em eixo de índice alto (a20) |
| Select, Start e captura ampla | Select/Start nos índices 13, 17 e 24. **Reprodução do travamento:** com 6 eixos de giroscópio variando o tempo todo, a medição os detecta e o Start (b9) é capturado. Sensor que não apareceu na medição passa a ser ignorado em cerca de 2 s e o Select é capturado. Botão preso em repouso não bloqueia os outros e volta a valer depois de solto |
| Diagnóstico | `describeActivity` lista botões (`pressed`, `touched`, valor > 0,15) e eixos fora do repouso (incluindo chapéu apontando), sem sensores. `createBaseline` calcula média, sensores e botões presos. **Segurança:** a leitura para em 32 botões e 32 eixos, mesmo com 200 expostos |

Gatilhos traseiros (L2/R2 / ZL/ZR) e calibração (20 testes):

| Grupo | O que garante |
| --- | --- |
| Gatilhos L2/R2 em `buttons[]` e `axes[]` (9) | Gatilho em botão só com `pressed`, ou com valor acima de 0,35 (0,3 não conta). Gatilho em eixo com repouso -1, +1 e 0. Eixo que o Chrome reporta 0 até o 1º movimento: o repouso real (-1) vem da soltura. Eixo que "acorda" de 0 para -1 sozinho vira repouso, não aperto fantasma. Segurar não captura (só ao soltar). Gatilho em botão e eixo ao mesmo tempo: o botão tem preferência. Oscilação de analógico dentro da zona morta não conta |
| Outros controles na captura (3) | Botão, direção de chapéu (sem diagonal) e analógico; passo de analógico ignora eixo de gatilho; começar com botão apertado não captura |
| Junção com o perfil automático (6) | Calibrar só L2/R2 mantém o resto. Gatilho no eixo do analógico direito tira esse analógico (sem fantasma). Botão calibrado sai do controle que o usava. Pares legítimos ficam (D-Pad no mesmo eixo, outras direções do chapéu). Gatilho num eixo de D-Pad tira o D-Pad desse eixo. **Segurança:** calibração adulterada não passa |
| Leitura dos gatilhos calibrados (2) | Eixo com repouso +1: 0 solto, 0,5 no meio, 1 no fundo. Botão com `pressed: true` e valor baixo conta como apertado |

Os 21 restantes (perfis, escolha do perfil, eixos sem fantasma e segurança) seguem como antes:

| Grupo | O que garante |
| --- | --- |
| Perfil padrão (4) | Cada índice W3C vira o botão da tela na mesma posição; gatilhos analógicos 6/7; Y dos analógicos invertido (cima = positivo) e zona morta; nomes lógicos iguais aos do protocolo |
| Escolha do perfil (2) | Padrão, Ace Pocket pelo nome, genéricos pelo número de botões; escolha salva vence a detecção; "auto" volta para a detecção |
| Perfis não padrão (4) | Layout Switch troca A↔B e X↔Y e mantém o resto; HID genérico (ordem Linux/Android, D-Pad em eixos); DirectInput (□✕○△ e chapéu no eixo 9); as 8 direções do chapéu e o repouso |
| Sem disparo fantasma (3) | Gatilho em eixo que o navegador reporta 0 antes de mexer não dispara; eixo de gatilho usado como D-Pad nunca fica apertado; histerese entre 0,5 e 0,3 |
| **Segurança** (7) | NaN, Infinity, texto e listas nulas viram zero sem exceção; perfil com índices inválidos, campos estranhos e `__proto__` é limpo; até 3 vínculos; `localStorage` com JSON inválido, gigante, `__proto__`, `toString` e tipos errados não passa; no máximo 8 manetes; `gamepad.id` sem caracteres de controle e com até 128 caracteres; perfis embutidos congelados |
| Calibração (1) | O perfil calibrado reproduz o que foi apertado. Os testes do detector antigo (`detectInput` e `isAtRest`) foram substituídos pelos de `createCapture`, acima |

## Testes da página do celular no navegador (39)

Arquivo: `tests/controller-ui.test.mjs`, com o apoio de `tests/support/browser.mjs`. Os 25 primeiros estão descritos abaixo. Os 14 da manete física:

| Grupo | Teste | O que garante |
| --- | --- | --- |
| Gatilhos | `calibrar só L2/R2 em eixos (repouso -1 começando em 0, e repouso +1) …` | **Calibrar só L2/R2 (ZL/ZR)** com L2 num eixo que o Chrome reporta 0 até mexer (repouso real -1) e R2 num eixo invertido (repouso +1). A tela pede "Agora solte." enquanto o gatilho está apertado. Salva `{ a: 4, dir: 1, rest: -1 }` e `{ a: 5, dir: -1, rest: -1 }`. Em repouso, L2 e R2 ficam em 0 (sem fantasma); meio curso dá ~128; o ✕ continua no perfil automático |
| Gatilhos | `calibrar L2/R2 que chegam em buttons[] só com pressed …` | Gatilhos nos botões 18 e 19 com `pressed: true` e `value: 0` são capturados e depois leem 255 |
| Diagnóstico | `diagnóstico ao vivo mostra os índices crus …` | Com 20 botões e 8 eixos, sendo a7 um sensor: "20 botões, 8 eixos"; "Sensores ignorados: a7"; ao apertar, "Botões: b17 b18(toque)" e "Eixos: a6=+1.00"; o sensor não aparece como eixo ativo |
| Diagnóstico | `diagnóstico mostra uma segunda manete …` | Duas manetes: o botão b2 da segunda aparece em "Outra manete [1] …". **Segurança:** o nome com `<b>` aparece como texto |
| Calibração | `REPRODUÇÃO: com giroscópio …` | Com 6 eixos de sensor mudando a cada 10 ms, "Calibrar só L2/R2" captura L2 no botão 21 e R2 no eixo 6 (0 do Chrome soltando em -1) |
| Manete | `DirectInput não padrão: …` | Manete com `mapping: ""`, 13 botões e chapéu no eixo 9: botão 1 = A, chapéu para cima = D-Pad ↑; o painel mostra o perfil e "Apertado agora" |
| Manete | `Ace Pocket (layout Switch): …` | O nome "AceGamer Pocket Controller" escolhe o layout Switch; o índice 1 (botão de baixo) chega como A |
| Manete | `trocar o perfil na lista …` | A troca vale na hora e é salva para aquele `gamepad.id` |
| Calibração | `calibração: aperta na manete …` | 4 passos capturados (botões 7, 6, 5, 4 → ✕ ○ □ △); nada é enviado ao jogo durante a calibração; botão repetido é recusado; o resto é pulado; o perfil é salvo e continua valendo depois de recarregar a página |
| Calibração | `cancelar a calibração não salva nada` | Nada no `localStorage`; segue no perfil padrão |
| **Segurança** | `analógico parado com ruído …` | Ruído a cada 2 ms dentro da zona morta: no máximo o sinal de vida (≤ 2 pacotes/s). Movimento real a cada 2 ms: no máximo ~60 pacotes/s |
| **Segurança** | `nome malicioso da manete …` | `gamepad.id` com `<img onerror>` e `<script>` aparece como texto; nenhum elemento é criado; nenhum script roda |
| **Segurança** | `perfis de manete adulterados …` | Calibração com índice 99999 e `__proto__` no `localStorage` é ignorada; o perfil padrão é usado |
| **Segurança** | `JSON quebrado no localStorage …` | A manete continua funcionando |

Testes da v0.2.1 anterior (25):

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
| Manetes físicas reais (Ace Pocket e outras) | Os perfis são testados com manetes simuladas. Os índices reais de cada aparelho só se confirmam no teste manual (roteiro, passo 10) |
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
| 10 | Ligar a Ace Pocket (AceGamer) por Bluetooth, nos modos N-S e X-Input | Anote o nome que aparece em "Manete conectada" e o perfil escolhido. Confira em "Apertado agora" se o botão de baixo vira A/✕. Se não virar, teste os outros perfis e anote qual funcionou, para ajustar a detecção automática |
| 11 | Calibrar uma manete qualquer e recarregar a página | A calibração continua valendo |
| 12 | Com a Ace Pocket, tocar em **Calibrar só L2/R2 (ZL/ZR)** e apertar/soltar ZL e ZR | Os dois passos terminam. Em "Apertado agora", nada aparece com os gatilhos soltos; L2/R2 (ou LT/RT) aparecem ao apertar. Os outros botões continuam iguais |
| 13 | Com a Ace Pocket parada, ler a linha **Diagnóstico**; depois apertar Select, Start, ZL e ZR, um de cada vez, nos modos N-S e X-Input | Anote o total de botões e eixos, os "Sensores ignorados" e o que aparece para cada botão (por exemplo, `b8`, `a4=+1.00`, ou "Outra manete …"). Se nada aparecer, o botão não chega ao navegador |

## Candidatos a próximos testes

1. Hub com relógio injetável, para cobrir a expiração do pareamento e a troca de modo depois do intervalo.
2. Teste do servidor para o tempo de silêncio.
3. Vitest para `useTheme` e para os componentes `PlayerSlots` e `PairingDialog`.
4. Reconexão do `controller.js` (fechar o WebSocket falso e conferir a retomada) em `tests/controller-ui.test.mjs`.
