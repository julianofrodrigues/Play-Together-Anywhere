import { onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AudioChoice, CaptureSource, RouteProfile, StreamSnapshot, StreamSources } from "../types";
import { startDeviceCapture, stopDeviceCapture } from "./useScreenCapture";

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
  /** (v0.6.0) Apps abertos com janela, para "Som de outro app". */
  const audioApps = () => invoke<string[]>("stream_audio_apps");
  /**
   * (v0.6.0) `audio`: de onde vem o som no PC (só a janela, outro app, o PC sem alguns apps, ou
   * tudo). `mobileExclude`: pacotes Android cujo som fica fora (celular como transmissor).
   */
  const start = (source: CaptureSource, linkIds: number[], audio?: AudioChoice | null, mobileExclude: string[] = []) =>
    run(async () => {
      // (v0.5.5) Tela do celular: o sistema pede o consentimento ANTES de a transmissão existir,
      // e a captura só é desligada de novo se a transmissão não puder começar.
      if (source.kind === "device") await startDeviceCapture(0, true, mobileExclude);
      try {
        await invoke("stream_start", { source, linkIds, audio: source.kind === "device" ? null : (audio ?? null) });
      } catch (e) {
        if (source.kind === "device") await stopDeviceCapture();
        throw e;
      }
    });
  /** (v0.5.5) O mouse de quem assiste pode tocar a tela deste celular. */
  const setTouchControl = (enabled: boolean) => run(() => invoke("stream_touch_control", { enabled }));
  /** (v0.5.5) Qualidade da transmissão: automática, rede local (alta) ou Internet (baixa). */
  const setProfile = (profile: RouteProfile) => run(() => invoke("stream_profile", { profile }));
  const invite = (linkId: number) => run(() => invoke("stream_invite", { linkId }));
  const stop = () =>
    run(async () => {
      await invoke("stream_stop");
      await stopDeviceCapture(); // no Desktop não faz nada
    });
  const refuse = (sid: number) =>
    run(() => invoke("stream_viewer_leave", { sid, reason: "Recusou a transmissão." }));
  const rejoin = (sid: number) => run(() => invoke("stream_viewer_rejoin", { sid }));
  const dismiss = (sid: number) => run(() => invoke("stream_viewer_dismiss", { sid }));
  const clearNotice = () => run(() => invoke("stream_clear_notice"));

  return {
    snapshot,
    error,
    busy,
    sources,
    audioApps,
    start,
    invite,
    stop,
    refuse,
    rejoin,
    dismiss,
    clearNotice,
    setTouchControl,
    setProfile,
  };
}
