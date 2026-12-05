import { ref, onMounted, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ControllersSnapshot } from "../types";

/** Mesmo nome de `CONTROLLERS_EVENT` em src-tauri/src/lib.rs. */
const CONTROLLERS_EVENT = "controllers-changed";

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

/** Slots P1 a P4 em tempo real (evento do backend) e ações sobre eles. */
export function useControllers() {
  const snapshot = ref<ControllersSnapshot | null>(null);
  const error = ref<string | null>(null);
  let unlisten: UnlistenFn | undefined;
  let disposed = false;

  onMounted(async () => {
    const off = await listen<ControllersSnapshot>(CONTROLLERS_EVENT, (e) => {
      snapshot.value = e.payload;
    });
    if (disposed) return off();
    unlisten = off;
    try {
      snapshot.value = await invoke<ControllersSnapshot>("controllers_snapshot");
    } catch (e) {
      error.value = errorMessage(e);
    }
  });

  onUnmounted(() => {
    disposed = true;
    unlisten?.();
  });

  async function disconnect(id: string): Promise<void> {
    error.value = null;
    try {
      await invoke("controller_disconnect", { id });
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  async function move(id: string, slot: number): Promise<void> {
    error.value = null;
    try {
      await invoke("controller_move", { id, slot });
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  return { snapshot, error, disconnect, move };
}
