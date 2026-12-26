import { onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { TvInfo, TvSnapshot } from "../types";

/** Mesmo nome de `TV_EVENT` em src-tauri/src/tv.rs. */
const TV_EVENT = "tv-changed";

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

/** (v0.6.0) TVs na mesma rede: endereço da página, pedidos (Aceitar/Recusar) e TVs conectadas. */
export function useTv() {
  const snapshot = ref<TvSnapshot>({ pending: [], tvs: [] });
  const urls = ref<string[]>([]);
  const error = ref<string | null>(null);
  let unlisten: UnlistenFn | undefined;
  let disposed = false;

  async function refresh(): Promise<void> {
    try {
      const info = await invoke<TvInfo>("tv_info");
      urls.value = info.urls;
      snapshot.value = info.snapshot;
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  onMounted(async () => {
    const off = await listen<TvSnapshot>(TV_EVENT, (e) => {
      snapshot.value = e.payload;
    });
    if (disposed) return off();
    unlisten = off;
    await refresh();
  });

  onUnmounted(() => {
    disposed = true;
    unlisten?.();
  });

  async function decide(id: number, accept: boolean): Promise<void> {
    error.value = null;
    try {
      await invoke("tv_decide", { id, accept });
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  async function disconnect(id: number): Promise<void> {
    error.value = null;
    try {
      await invoke("tv_disconnect", { id });
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  return { snapshot, urls, error, refresh, decide, disconnect };
}
