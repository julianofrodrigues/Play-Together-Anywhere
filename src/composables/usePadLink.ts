import { computed, readonly, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { PadLinkStatus } from "../types";
import { isMobile } from "./usePlatform";
import { applyHostLayout, usePadLayout } from "./usePadLayout";
import { padLinkActive, qrKind, wrongQrMessage } from "./padLinkQr";
import { holdControllerSession } from "./useControllerSession";

/**
 * (v0.5.6) Modo controle direto: o celular vira controle do PC só com o QR Code do botão
 * "Conectar Controle Celular", sem identidade, convite ou sala de amigo (`src-tauri/src/pad_link.rs`).
 *
 * Estado do módulo: um só por app, para a tela de boas-vindas e o painel verem a mesma conexão.
 */

/** Mesmo nome de `PAD_LINK_EVENT` em src-tauri/src/lib.rs. */
const PAD_LINK_EVENT = "pad-link-status";

const status = ref<PadLinkStatus | null>(null);
const error = ref<string | null>(null);
const busy = ref(false);
const scanning = ref(false);
let started = false;

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

const connected = computed(() => status.value?.phase === "connected" || status.value?.phase === "reconnecting");
const active = computed(() => padLinkActive(status.value));

function start(): void {
  if (started || !isMobile) return;
  started = true;
  void listen<PadLinkStatus>(PAD_LINK_EVENT, (e) => {
    status.value = e.payload;
  });
  void invoke<PadLinkStatus>("pad_link_status")
    .then((s) => {
      status.value ??= s;
    })
    .catch(() => {});
  // O PC pode pôr o aparelho em D-Input (XInput cheio), como na sala de um amigo.
  watch(
    () => [status.value?.forcedDinput ?? false, status.value?.modeNotice ?? 0] as const,
    ([forced], old) => {
      if (forced) applyHostLayout("dinput");
      else if (old?.[0]) applyHostLayout(null);
    },
  );
  // Conectado: Foreground Service da sessão de controle (tela bloqueada, manete física nativa).
  watch(
    () => [connected.value, status.value?.slot ?? null] as const,
    ([on, slot]) => holdControllerSession("pad-link", on, `${slot ? `P${slot}` : "Controle"} no PC ${status.value?.host ?? ""}`.trim()),
    { immediate: true },
  );
}

export function usePadLink() {
  start();
  const { layout } = usePadLayout();

  async function connect(qr: string, name: string): Promise<void> {
    error.value = null;
    const kind = qrKind(qr);
    if (kind !== "controller") {
      error.value = wrongQrMessage(kind);
      return;
    }
    busy.value = true;
    try {
      await invoke("pad_link_connect", { qr: qr.trim(), name, dinput: layout.value === "dinput" });
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      busy.value = false;
    }
  }

  /** Lê o QR Code pela câmera (mesmo plugin do convite) e conecta. */
  async function scan(name: string): Promise<void> {
    if (scanning.value) return;
    scanning.value = true;
    error.value = null;
    try {
      const { checkPermissions, requestPermissions, scan: read, Format } = await import("@tauri-apps/plugin-barcode-scanner");
      let perm = await checkPermissions();
      if (perm !== "granted") perm = await requestPermissions();
      if (perm !== "granted") {
        error.value = "Sem permissão da câmera. Libere a câmera nas configurações do celular para ler o QR Code.";
        return;
      }
      const result = await read({ windowed: false, formats: [Format.QRCode] });
      await connect(result.content, name);
    } catch (e) {
      const msg = errorMessage(e);
      if (!/cancel/i.test(msg)) error.value = "Não foi possível ler o QR Code. Tente de novo ou cole o link.";
    } finally {
      scanning.value = false;
    }
  }

  async function leave(): Promise<void> {
    await invoke("pad_link_leave").catch(() => {});
  }

  return {
    status: readonly(status),
    error: readonly(error),
    busy: readonly(busy),
    scanning: readonly(scanning),
    connected,
    active,
    connect,
    scan,
    leave,
  };
}
