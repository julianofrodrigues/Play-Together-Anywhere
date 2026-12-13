import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { FriendStatus, KnownHost } from "../types";
import { buildPacket, samePacket } from "./friendPacket";
import { streamViewerActive } from "./useStream";
import { applyHostLayout } from "./usePadLayout";

/**
 * (v0.5.2) A tela de controle do celular (ControllerView) está aberta e cuida da entrada. Enquanto
 * isso, o laço da Gamepad API abaixo fica parado para não haver duas fontes. No Desktop é sempre falso.
 */
export const mobileControllerActive = ref(false);

/** Mesmo nome de `FRIEND_EVENT` em src-tauri/src/lib.rs. */
const FRIEND_EVENT = "friend-status";
const POLL_MS = 16;

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

/** Primeira manete com layout padrão (a Gamepad API só libera depois do primeiro botão apertado). */
function firstPad(): Gamepad | null {
  for (const gp of navigator.getGamepads?.() ?? []) {
    if (gp && gp.connected && gp.mapping === "standard") return gp;
  }
  return null;
}

/**
 * Lado do cliente: entrar na sala de um amigo com um link de convite.
 * Enquanto conectado, envia ao PC dele o estado de uma manete ligada a este computador.
 */
export function useFriend() {
  const status = ref<FriendStatus | null>(null);
  const hosts = ref<KnownHost[]>([]);
  const error = ref<string | null>(null);
  const busy = ref(false);
  let unlisten: UnlistenFn | undefined;
  let disposed = false;
  let timer: ReturnType<typeof setInterval> | undefined;
  let seq = 0;
  let last: Uint8Array | null = null;
  /** (v0.4.3) Já houve manete física nesta conexão: o "soltar tudo" continua marcado como física. */
  let hadPad = false;

  const active = computed(() => {
    const p = status.value?.phase;
    return p === "discovering" || p === "connecting" || p === "awaitingHost" || p === "waitingApproval" || p === "connected";
  });
  const connected = computed(() => status.value?.phase === "connected");

  async function refreshHosts(): Promise<void> {
    try {
      hosts.value = await invoke<KnownHost[]>("friend_hosts");
    } catch (e) {
      error.value = errorMessage(e);
    }
  }

  onMounted(async () => {
    const off = await listen<FriendStatus>(FRIEND_EVENT, (e) => {
      status.value = e.payload;
    });
    if (disposed) return off();
    unlisten = off;
    try {
      status.value = await invoke<FriendStatus>("friend_status");
    } catch (e) {
      error.value = errorMessage(e);
    }
    await refreshHosts();
  });

  onUnmounted(() => {
    disposed = true;
    unlisten?.();
    stopSending();
  });

  function stopSending(): void {
    clearInterval(timer);
    timer = undefined;
    last = null;
    hadPad = false;
  }

  function startSending(): void {
    if (timer) return;
    timer = setInterval(() => {
      // Com o player aberto, a manete vai pelo canal da transmissão. (v0.5.2) Com a tela de
      // controle do celular aberta, quem envia é ela (toque, manete nativa ou Gamepad API).
      if (streamViewerActive.value || mobileControllerActive.value) {
        last = null;
        return;
      }
      // Se a manete some por um instante (janela sem foco, cabo USB), o pacote neutro
      // ainda diz "manete física"; senão o P1 oscilava entre "física" e "toque".
      const pad = firstPad();
      if (pad) hadPad = true;
      const packet = buildPacket(pad, seq++, hadPad);
      if (samePacket(last, packet)) return;
      last = packet;
      void invoke("friend_input", { packet: Array.from(packet) }).catch(() => {});
    }, POLL_MS);
  }

  // (v0.5.5) XInput cheio no PC do dono da sala: o controle do app abre direto em D-Input.
  // `modeNotice` muda a cada aviso do PC, então o layout volta ao D-Input mesmo se o usuário
  // trocou para XInput com o XInput ainda cheio. Sem aviso (ou fora da sala), vale a preferência.
  watch(
    () => [status.value?.forcedDinput ?? false, status.value?.modeNotice ?? 0] as const,
    ([forced], old) => {
      if (forced) applyHostLayout("dinput");
      else if (old?.[0]) applyHostLayout(null);
    },
  );

  watch(connected, (isConnected) => {
    if (isConnected) startSending();
    else stopSending();
    if (isConnected) void refreshHosts();
  });

  async function run(action: () => Promise<unknown>): Promise<void> {
    busy.value = true;
    error.value = null;
    try {
      await action();
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      busy.value = false;
    }
  }

  const join = (link: string) => run(() => invoke("friend_join", { link }));
  const reconnect = (publicKey: string) => run(() => invoke("friend_reconnect", { publicKey }));
  const leave = () => run(() => invoke("friend_leave"));
  const forget = (publicKey: string) =>
    run(async () => {
      await invoke("friend_forget_host", { publicKey });
      await refreshHosts();
    });

  return { status, hosts, error, busy, active, connected, join, reconnect, leave, forget };
}
