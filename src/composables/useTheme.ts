import { ref, readonly } from "vue";
import type { ThemeId } from "../types";

const STORAGE_KEY = "pta:theme";
const DEFAULT_THEME: ThemeId = "dark-redmagic";

function isTheme(value: unknown): value is ThemeId {
  return value === "dark-redmagic" || value === "light-xbox360";
}

function readStored(): ThemeId {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    return isTheme(stored) ? stored : DEFAULT_THEME;
  } catch {
    return DEFAULT_THEME;
  }
}

// Estado compartilhado por toda a aplicação.
const theme = ref<ThemeId>(readStored());

function apply(next: ThemeId): void {
  document.documentElement.dataset.theme = next;
}

export function initTheme(): void {
  apply(theme.value);
}

export function useTheme() {
  function setTheme(next: ThemeId): void {
    theme.value = next;
    apply(next);
    try {
      localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Sem persistência disponível: o tema vale apenas para esta sessão.
    }
  }

  function toggleTheme(): void {
    setTheme(theme.value === "dark-redmagic" ? "light-xbox360" : "dark-redmagic");
  }

  return { theme: readonly(theme), setTheme, toggleTheme };
}
