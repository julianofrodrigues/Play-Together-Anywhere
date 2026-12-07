import { computed, readonly, ref } from "vue";
import { Channel, invoke } from "@tauri-apps/api/core";
import { isMobile } from "./usePlatform";

/**
 * (v0.5.2) Ponte com o plugin nativo `pta-controller` (src-tauri/plugins/pta-controller).
 *
 * - Lista as manetes físicas conectadas ao celular (Bluetooth ou USB-C/OTG) e é avisada em tempo
 *   real quando uma conecta ou desconecta (Android InputManager / iOS GameController).
 * - A leitura dos botões não passa por aqui: o código nativo entrega direto ao Rust.
 * - Sessão de controle: Foreground Service com WakeLock (Android), tela ligada e Modo Economia OLED.
 *
 * Estado do módulo: um só por app. No Desktop nada disso roda (`available` fica falso).
 */

export interface NativePadInfo {
  id: number;
  name: string;
  connection: "usb" | "bluetooth";
  battery?: { level: number; charging: boolean };
  vendorId?: number;
  productId?: number;
}

export interface NativeSnapshot {
  pads: NativePadInfo[];
  primaryId?: number;
  /** A ponte JNI/FFI com o Rust está funcionando. Sem ela, o app usa a Gamepad API (fallback). */
  bridge: boolean;
  /** A leitura nativa está ligada (sessão de controle aberta). */
  capturing: boolean;
  /** Resposta de `start`: o controle continua com a tela bloqueada (Foreground Service). */
  background?: boolean;
}

const snapshot = ref<NativeSnapshot | null>(null);
const available = ref(false);
const background = ref<boolean | null>(null);
let watching: Promise<boolean> | null = null;

const CMD = "plugin:pta-controller|";

/** Começa a acompanhar as manetes. Chamar de novo não duplica. */
export function watchNativePads(): Promise<boolean> {
  if (!isMobile) return Promise.resolve(false);
  watching ??= (async () => {
    try {
      const channel = new Channel<NativeSnapshot>();
      channel.onmessage = (s) => {
        snapshot.value = s;
      };
      snapshot.value = await invoke<NativeSnapshot>(`${CMD}watch`, { channel });
      available.value = true;
    } catch {
      // Plugin ausente (navegador, versão antiga do app): segue com a Gamepad API.
      available.value = false;
      watching = null;
    }
    return available.value;
  })();
  return watching;
}

/** Abre (ou atualiza o texto de) a sessão de controle. */
export async function startControllerSession(title: string, text: string): Promise<void> {
  if (!(await watchNativePads())) return;
  try {
    const s = await invoke<NativeSnapshot>(`${CMD}start`, { title, text });
    snapshot.value = s;
    background.value = s.background ?? null;
  } catch {
    background.value = false;
  }
}

export async function stopControllerSession(): Promise<void> {
  if (!available.value) return;
  background.value = null;
  await invoke(`${CMD}stop`).catch(() => {});
}

export async function setOled(on: boolean): Promise<void> {
  if (available.value) await invoke(`${CMD}oled`, { on }).catch(() => {});
}

export async function setLandscape(on: boolean): Promise<void> {
  if (available.value) await invoke(`${CMD}landscape`, { on }).catch(() => {});
}

/** Só a tela de controle aparece por cima da tela de bloqueio (Android). */
export async function setShowOverLockScreen(on: boolean): Promise<void> {
  if (available.value) await invoke(`${CMD}lockscreen`, { on }).catch(() => {});
}

/**
 * Pede o desbloqueio do aparelho (PIN, digital) antes de sair da tela de controle. Sem o plugin
 * (Desktop, navegador) não há o que desbloquear. Se o pedido falhar, não libera.
 */
export async function ensureUnlocked(): Promise<boolean> {
  if (!available.value) return true;
  try {
    return (await invoke<{ unlocked: boolean }>(`${CMD}unlock`)).unlocked === true;
  } catch {
    return false;
  }
}

export function useNativePad() {
  const primary = computed<NativePadInfo | null>(() => {
    const s = snapshot.value;
    if (!s || !s.pads.length) return null;
    return s.pads.find((p) => p.id === s.primaryId) ?? s.pads[0];
  });
  /** A manete física é lida pelo código nativo agora (tem prioridade sobre o toque). */
  const nativeActive = computed(() => Boolean(snapshot.value?.bridge && snapshot.value.capturing && primary.value));
  /** Usar a Gamepad API da WebView: plugin ausente ou ponte nativa quebrada. */
  const useFallback = computed(() => !available.value || snapshot.value?.bridge === false);
  return {
    snapshot: readonly(snapshot),
    available: readonly(available),
    background: readonly(background),
    primary,
    nativeActive,
    useFallback,
  };
}
