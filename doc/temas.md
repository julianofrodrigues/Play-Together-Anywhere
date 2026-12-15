# Temas e design tokens

Arquivos: `src/styles/tokens.css`, `src/styles/base.css`, `src/composables/useTheme.ts`.

## Como funciona

- O tema ativo é o atributo `data-theme` do elemento `<html>`.
- `tokens.css` define as variáveis CSS de cada tema. Trocar o atributo reaplica todas de uma vez, sem transição.
- Componentes usam só `var(--...)`. Não há cores literais fora de `tokens.css`.
- A escolha fica em `localStorage` (chave `pta:theme`). Um script em `index.html` aplica o tema salvo antes da primeira pintura, para não piscar.
- Tema padrão: `dark-redmagic`.

## Temas

Os nomes exibidos na interface são **Escuro** e **Claro**. Os identificadores internos não mudam.

| Identificador | Nome na interface | Inspiração |
| --- | --- | --- |
| `dark-redmagic` | Escuro | RedMagic 11 Pro, futurista |
| `light-xbox360` | Claro | Dashboard do Xbox 360, limpa |

### Cores

| Token | Escuro | Claro |
| --- | --- | --- |
| `--bg` | `#07070A` | `#EFEADF` |
| `--surface` | `#11131A` | `#FAF6EE` |
| `--surface-raised` | `#181B24` | `#F4EFE4` |
| `--border-strong` | `#B91C1C` | `#107C10` |
| `--text` | `#E9EAF0` | `#182018` |
| `--accent` | `#B91C1C` | `#107C10` |
| `--accent-bright` | `#EF233C` | `#22A822` |

**Fundo creme (v0.2.1).** No tema Claro, só os fundos mudaram, para reduzir o brilho: `--bg` `#F3F5F4` → `#EFEADF`, `--surface` `#FFFFFF` → `#FAF6EE`, `--surface-raised` `#F8FAF8` → `#F4EFE4`, e o gradiente `--bg-decoration` passou a partir de `#F7F2E8`. Texto, bordas e destaques não mudaram. O contraste do texto continua acima de 4,5:1 (`--text-muted` `#566257` sobre `#EFEADF` dá cerca de 5,3:1). O fundo do QR Code (`PairingDialog.vue`) continua branco, porque os leitores precisam de contraste máximo.

### Forma

| Token | Escuro | Claro |
| --- | --- | --- |
| `--cut` | 14px (cantos cortados) | 0 |
| `--radius` | 0 | 10px |
| `--panel-clip` | polígono com 2 cantos cortados | `none` |

A borda fina diagonal do tema Escuro vem de um painel externo colorido com o interior recortado por um polígono ligeiramente menor (`--panel-clip-inner`). Assim a linha diagonal mantém cerca de 1px.

## Tokens disponíveis

- **Superfícies:** `--bg`, `--surface`, `--surface-raised`, `--bg-decoration`
- **Bordas:** `--border`, `--border-strong`
- **Texto:** `--text`, `--text-muted`
- **Destaque:** `--accent`, `--accent-bright`, `--on-accent`, `--focus-ring`
- **Estado:** `--ok`, `--danger`
- **Efeito:** `--glow`
- **Forma:** `--cut`, `--radius`, `--panel-clip`, `--panel-clip-inner`, `--button-clip`
- **Fixos (todos os temas):** `--font-sans`, `--font-mono`, `--space-1` a `--space-6`, `--text-sm`, `--text-md`, `--text-lg`, `--text-xl`

## Página do celular (v0.2.1)

A página do controle (`src-tauri/controller/`) usa este mesmo `tokens.css`, que o servidor entrega em `/tokens.css`. Não há cópia da paleta, então PC e celular sempre têm as mesmas cores.

- O celular tem seu próprio seletor de tema (**🌙 Escuro** / **☀️ Claro**). Ele usa os mesmos ids do PC e salva em `localStorage`, na chave `pta.theme` do navegador do celular. Celular e PC escolhem o tema de forma independente. O padrão é `dark-redmagic`.
- `controller.css` só acrescenta tokens próprios do controle:

  | Token | Uso |
  | --- | --- |
  | `--face-a`, `--face-b`, `--face-x`, `--face-y` | Cor do símbolo de cada botão de ação. Mudam com o tema e com o layout (`data-layout="xbox"` ou `"playstation"`) |
  | `--control-border` | Contorno de botões, analógicos e D-Pad: `--border-strong`, vermelho no Escuro e verde no Claro (azul no Claro com layout PlayStation) |
  | `--control-border-width` | 2px no Escuro (contorno reforçado), 1,5px no Claro |

- **Layout PlayStation no tema Claro:** o `controller.css` troca os destaques verdes por azul. Ficam `--accent` e `--border-strong` em `#0B5CC4`, e `--accent-bright` e `--focus-ring` em `#2B7DE9`. O △ fica `#38BDF8` no Escuro e `#0369A1` no Claro. É a única exceção à paleta do PC, e vale só nesse layout. O teste `sem verde no layout PlayStation` garante que nenhum verde sobrou.
- **(v0.5.5) O mesmo azul no controle do app:** `TouchController.vue` (botões) e `ControllerView.vue` (barra do topo, P1-P4 e botões da barra) usam os mesmos valores com `html[data-theme="light-xbox360"] … [data-layout="dinput"]`. O azul vale só na tela de controle; o painel do app segue a paleta do tema.

### Armadilha: `:global()` em `<style scoped>` (v0.5.5)

Num `<style scoped>` do Vue, `:global(X) .seletor` **não** vira "`.seletor` dentro de X": o Vue troca o seletor inteiro por `X`. Da v0.5.4 até a correção, `TouchController.vue` tinha `:global(html[data-theme="light-xbox360"]) .touch-pad[data-layout="dinput"]`, compilado como só `html[data-theme="light-xbox360"]`. Efeitos no app, no tema Claro:

- o azul do PlayStation (e as cores ✕ ○ □ △ do Claro) valia para o app inteiro, inclusive no layout XInput e no painel do PC;
- no layout D-Input, os botões de ação ficavam com as cores do tema **Escuro** (`#6EA8FF`, `#F472B6`, `#38BDF8`), diferentes da página web.

Para depender do tema dentro de um componente com escopo, escreva o seletor sem `:global`: `html[data-theme="light-xbox360"] .touch-pad { … }`. O Vue compila para `html[…] .touch-pad[data-v-…]`.

**Efeito visível da correção:** no tema Claro, o painel do app (no PC e no celular) volta ao verde do tema `light-xbox360`, como era até a v0.5.3. O azul fica só no controle em D-Input.
- Botão pressionado: fundo `--accent` com texto `--on-accent`, o que funciona nos dois temas. **Nunca** mude tamanho ou posição no estado pressionado (`transform`, `width`, `margin`…): isso causava o flicker corrigido na v0.2.1 (veja [historico.md](historico.md)). O teste `o estado pressionado não muda o tamanho nem a posição do botão` falha se isso voltar.
- A cor da barra do navegador (`<meta name="theme-color">`) acompanha o `--bg` do tema.

## Logotipo e ícone (v0.5.5)

| Uso | Arquivo | Origem |
| --- | --- | --- |
| Marca no painel, tema Escuro | `src/assets/brand/logo-dark.png` (192 px) | Controle com detalhes vermelhos, sem o nome |
| Marca no painel, tema Claro | `src/assets/brand/logo-light.png` (192 px) | Controle com detalhes verdes, sem o nome |
| Ícone do app (PC, Android, iOS) | `src-tauri/icons/source/app-icon.png` (1024 px) | Logotipo vermelho com o nome |
| Logotipo do README | `doc/img/logo.png` | Cópia do `128x128@2x.png` gerado do ícone |

- A marca fica na primeira linha do painel (`.dashboard__brand` em `DashboardView.vue`), com o botão de tema à direita, e não é um `<header>`. Ela tem 24 px de distância extra do topo da janela.
- A imagem troca com o tema pelo `useTheme()` (`:src` calculado), e não por CSS. Assim não há duas imagens no DOM nem o problema do `:global()` descrito abaixo.
- As imagens têm fundo escuro, então aparecem como um selo de 44 px com cantos arredondados (12 px) e sem sombra, nos dois temas.
- As imagens originais (1024 px) ficam fora do Git, na pasta `IMGS Play Remote Together/` do `.gitignore`. Para trocar o ícone, gere de novo com `npm run tauri icon src-tauri/icons/source/app-icon.png` (veja o passo do Android em [mobile.md](mobile.md)).

## Classes utilitárias (`base.css`)

`.panel` e `.panel__inner` (cartão com borda fina), `.label` (rótulo em caixa alta), `.btn` e `.btn--ghost` (botões).

## Adicionar um novo tema

1. Em `tokens.css`, crie um bloco `:root[data-theme="novo-id"]` com todas as variáveis de tema.
2. Em `src/types.ts`, adicione o id a `ThemeId`.
3. Em `useTheme.ts`, inclua o id em `isTheme` e ajuste `toggleTheme`, que hoje alterna entre dois temas.
4. Em `index.html`, inclua o id na checagem do script inicial.
5. Atualize `ThemeToggle.vue` com o nome de exibição.
