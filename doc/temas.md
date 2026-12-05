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
| `--bg` | `#07070A` | `#F3F5F4` |
| `--surface` | `#11131A` | `#FFFFFF` |
| `--text` | `#E9EAF0` | `#182018` |
| `--accent` | `#B91C1C` | `#107C10` |
| `--accent-bright` | `#EF233C` | `#22A822` |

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

## Classes utilitárias (`base.css`)

`.panel` e `.panel__inner` (cartão com borda fina), `.label` (rótulo em caixa alta), `.btn` e `.btn--ghost` (botões).

## Adicionar um novo tema

1. Em `tokens.css`, crie um bloco `:root[data-theme="novo-id"]` com todas as variáveis de tema.
2. Em `src/types.ts`, adicione o id a `ThemeId`.
3. Em `useTheme.ts`, inclua o id em `isTheme` e ajuste `toggleTheme`, que hoje alterna entre dois temas.
4. Em `index.html`, inclua o id na checagem do script inicial.
5. Atualize `ThemeToggle.vue` com o nome de exibição.
