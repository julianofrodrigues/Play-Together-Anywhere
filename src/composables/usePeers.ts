import { onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { InviteInfo, PeersSnapshot } from "../types";

/** Mesmo nome de `PEERS_EVENT` em src-tauri/src/lib.rs. */
const PEERS_EVENT = "peers-changed";

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

/** Lado do host: convites, solicitações pendentes ("Aceitar / Recusar") e amigos confiáveis. */
export function usePeers() {
  const snapshot = ref<PeersSnapshot | null>(null);
  const error = ref<string | null>(null);
  let unlisten: UnlistenFn | undefined;
  let disposed = false;

  onMounted(async () => {
    const off = await listen<PeersSnapshot>(PEERS_EVENT, (e) => {
      snapshot.value = e.payload;
    });
    if (disposed) return off();
    unlisten = off;
    try {
      snapshot.value = await invoke<PeersSnapshot>("peers_snapshot");
    } catch (e) {
      error.value = errorMessage(e);
    }
  });

  onUnmounted(() => {
    disposed = true;
    unlisten?.();
  });

  async function decide(id: number, accept: boolean, trust: boolean): Promise<void> {
    error.value = null;
    try {
      await invoke("peer_decide", { id, accept, trust });
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  async function untrust(publicKey: string): Promise<void> {
    error.value = null;
    try {
      await invoke("peer_untrust", { publicKey });
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  async function createInvite(): Promise<InviteInfo> {
    return invoke<InviteInfo>("invite_create");
  }

  async function cancelInvite(hint: string): Promise<void> {
    await invoke("invite_cancel", { hint }).catch(() => {});
  }

  async function submitAnswer(code: string): Promise<void> {
    await invoke("invite_submit_answer", { code });
  }

  return { snapshot, error, decide, untrust, createInvite, cancelInvite, submitAnswer };
}
