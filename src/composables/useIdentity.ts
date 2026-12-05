import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { PublicIdentity } from "../types";

type Phase = "loading" | "onboarding" | "ready" | "error";

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

export function useIdentity() {
  const phase = ref<Phase>("loading");
  const identity = ref<PublicIdentity | null>(null);
  const error = ref<string | null>(null);
  const busy = ref(false);

  async function load(): Promise<void> {
    phase.value = "loading";
    error.value = null;
    try {
      const found = await invoke<PublicIdentity | null>("get_identity");
      identity.value = found;
      phase.value = found ? "ready" : "onboarding";
    } catch (e) {
      error.value = errorMessage(e);
      phase.value = "error";
    }
  }

  /** Retorna true em caso de sucesso; em falha, preenche `error` e permanece no onboarding. */
  async function create(nick: string): Promise<boolean> {
    busy.value = true;
    error.value = null;
    try {
      identity.value = await invoke<PublicIdentity>("create_identity", { nick });
      phase.value = "ready";
      return true;
    } catch (e) {
      error.value = errorMessage(e);
      return false;
    } finally {
      busy.value = false;
    }
  }

  return { phase, identity, error, busy, load, create };
}
