import { onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { CaptureSource, StreamSnapshot, StreamSources } from "../types";

/** Mesmo nome de `STREAM_EVENT` em src-tauri/src/lib.rs. */
const STREAM_EVENT = "stream-changed";

/**
 * Ligado enquanto o player está aberto e visível. Nesse tempo as manetes vão
 * pelo canal da transmissão, e `useFriend` para de enviar pela sessão da sala
 * (senão o mesmo controle chegaria duas vezes).
 */
export const streamViewerActive = ref(false);

/**
 * (v0.4.3) Tentativas seguidas de reconexão automática do player. Fica aqui (fora do componente)
 * porque cada reconexão cria um player novo, que não lembraria do contador. Zera quando a imagem
 * volta ("connected") ou quando o usuário sai.
 */
export const streamRetry = { sid: 0, count: 0 };

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

/** Transmissão de tela: quem pode receber, a sua transmissão e as que chegam. */
export function useStream() {
  const snapshot = ref<StreamSnapshot | null>(null);
  const error = ref<string | null>(null);
  const busy = ref(false);
  let unlisten: UnlistenFn | undefined;
  let disposed = false;

  onMounted(async () => {
    const off = await listen<StreamSnapshot>(STREAM_EVENT, (e) => {
      snapshot.value = e.payload;
    });
    if (disposed) return off();
    unlisten = off;
    try {
      snapshot.value = await invoke<StreamSnapshot>("stream_snapshot");
    } catch (e) {
      error.value = errorMessage(e);
    }
  });

  onUnmounted(() => {
    disposed = true;
    unlisten?.();
  });

  async function run(action: () => Promise<unknown>): Promise<boolean> {
    busy.value = true;
    error.value = null;
    try {
      await action();
      return true;
    } catch (e) {
      error.value = errorMessage(e);
      return false;
    } finally {
      busy.value = false;
    }
  }

  const sources = () => invoke<StreamSources>("stream_sources");
  const start = (source: CaptureSource, linkIds: number[]) => run(() => invoke("stream_start", { source, linkIds }));
  const invite = (linkId: number) => run(() => invoke("stream_invite", { linkId }));
  const stop = () => run(() => invoke("stream_stop"));
  const refuse = (sid: number) =>
    run(() => invoke("stream_viewer_leave", { sid, reason: "Recusou a transmissão." }));
  const rejoin = (sid: number) => run(() => invoke("stream_viewer_rejoin", { sid }));
  const dismiss = (sid: number) => run(() => invoke("stream_viewer_dismiss", { sid }));
  const clearNotice = () => run(() => invoke("stream_clear_notice"));

  return { snapshot, error, busy, sources, start, invite, stop, refuse, rejoin, dismiss, clearNotice };
}
