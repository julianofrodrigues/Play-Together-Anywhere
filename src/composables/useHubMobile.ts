import { onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { HubMobileStatus } from "../types";

/**
 * (v0.5.5) Modo Hub do celular Host: o P1 fica reservado ao próprio Host (quem entra começa no
 * P2) e, se o usuário quiser, os botões dos outros jogadores viram toques nesta tela
 * (`src-tauri/src/pad_touch.rs`). O estado vive no Rust; aqui só o espelho para a interface.
 */
export function useHubMobile() {
  const status = ref<HubMobileStatus>({ available: false, hostSlot: false, padTouch: false });
  const error = ref<string | null>(null);
  const busy = ref(false);

  async function refresh(): Promise<void> {
    try {
      status.value = await invoke<HubMobileStatus>("hub_mobile_status");
    } catch {
      /* backend antigo sem o comando: o painel fica escondido */
    }
  }

  async function set(hostSlot: boolean, padTouch: boolean): Promise<boolean> {
    busy.value = true;
    error.value = null;
    try {
      status.value = await invoke<HubMobileStatus>("hub_mobile_set", { hostSlot, padTouch });
      return true;
    } catch (e) {
      error.value = typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
      return false;
    } finally {
      busy.value = false;
    }
  }

  onMounted(refresh);
  return { status, error, busy, refresh, set };
}
