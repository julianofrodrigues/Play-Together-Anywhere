import { ref, watch } from "vue";
import { isMobile } from "./usePlatform";

/**
 * (v0.5.2) Resposta tátil do controle virtual. No celular usa o plugin oficial `haptics` do Tauri
 * (motor de vibração nativo); sem ele, a Vibration API da WebView. Pode ser desligada e a escolha
 * fica salva.
 */
const KEY = "pta:haptics";

function load(): boolean {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
}

const enabled = ref(load());
watch(enabled, (on) => {
  try {
    localStorage.setItem(KEY, on ? "on" : "off");
  } catch {
    /* sem persistência */
  }
});

type HapticsModule = typeof import("@tauri-apps/plugin-haptics");
let plugin: Promise<HapticsModule | null> | null = null;

function loadPlugin(): Promise<HapticsModule | null> {
  plugin ??= isMobile ? import("@tauri-apps/plugin-haptics").catch(() => null) : Promise.resolve(null);
  return plugin;
}

/** Toque curto ao apertar um botão. Nunca lança erro. */
export function tap(): void {
  if (!enabled.value) return;
  void loadPlugin().then(async (m) => {
    try {
      // O plugin devolve um Result em vez de lançar erro.
      if (m && (await m.impactFeedback("light")).status !== "error") return;
    } catch {
      /* cai para a Vibration API */
    }
    try {
      navigator.vibrate?.(12);
    } catch {
      /* sem vibração */
    }
  });
}

export function useHaptics() {
  return { enabled, tap };
}
