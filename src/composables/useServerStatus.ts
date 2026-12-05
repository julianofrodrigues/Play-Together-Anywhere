import { ref, onMounted, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ServerStatus } from "../types";

const POLL_INTERVAL_MS = 5000;

export function useServerStatus() {
  const status = ref<ServerStatus | null>(null);
  let timer: ReturnType<typeof setInterval> | undefined;

  async function refresh(): Promise<void> {
    try {
      status.value = await invoke<ServerStatus>("server_status");
    } catch (e) {
      status.value = {
        running: false,
        address: null,
        error: typeof e === "string" ? e : "Falha ao consultar o servidor local.",
      };
    }
  }

  onMounted(() => {
    void refresh();
    timer = setInterval(() => void refresh(), POLL_INTERVAL_MS);
  });
  onUnmounted(() => clearInterval(timer));

  return { status, refresh };
}
