import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { isMobile } from "./usePlatform";

/**
 * (v0.5.5) Captura da tela e do som interno do celular (o celular como transmissor).
 *
 * - **Android:** `MediaProjection` + `AudioPlaybackCapture` + `MediaCodec` num Foreground Service
 *   (`ScreenCaptureService.kt`). O sistema mostra o aviso "Começar a gravar ou transmitir?".
 * - **iOS:** `ReplayKit` Broadcast Upload Extension (`src-tauri/ios-broadcast-extension`). O app
 *   guarda a porta e o token do canal local no App Group e abre o seletor de transmissão do sistema.
 *
 * Aqui só ficam as chamadas ao plugin nativo e o estado. Quem manda a mídia ao amigo é o Rust
 * (`stream/ingest.rs`); a transmissão em si começa com `stream_start({ kind: "device" })`.
 */

const CMD = "plugin:pta-controller|";
/** Tempo para o usuário aceitar o aviso do sistema e o codificador começar. */
const CAPTURE_TIMEOUT_MS = 60_000;

export interface CaptureResult {
  /** Tamanho da imagem codificada (0 no iOS: a extensão informa depois, pelo canal local). */
  width: number;
  height: number;
  /** O som interno foi capturado (Android 10+ com permissão; no iOS, o som do app). */
  audio: boolean;
  /** (v0.6.0) Quantos apps de conversa instalados tiveram o som tirado (Android). */
  excluded?: number;
}

export interface AccessState {
  /** O sistema tem executor de toques (Android). */
  supported: boolean;
  /** O serviço de Acessibilidade do app está ligado. */
  enabled: boolean;
  /** A captura de tela está rodando. */
  capturing: boolean;
  /** Diagnóstico dos gestos no Android: enviados, concluídos, cancelados e recusados pelo sistema. */
  gestSent?: number;
  gestDone?: number;
  gestCancelled?: number;
  gestRefused?: number;
  /** Último problema que o Android reportou ao executar um gesto. */
  gestIssue?: string | null;
}

/** Quanto o usuário precisa saber depois de iniciar (por exemplo, "sem som"). */
export const captureNotice = ref<string | null>(null);
/** Estado do executor de toques, atualizado por `refreshAccess`. */
export const access = ref<AccessState>({ supported: false, enabled: false, capturing: false });

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

const isIos = /iPhone|iPad|iPod|Macintosh/i.test(typeof navigator === "undefined" ? "" : navigator.userAgent);

/** Este aparelho pode transmitir a própria tela. */
export const canCaptureDevice: boolean = isMobile;

/**
 * Pede a captura. No Android mostra o consentimento do sistema e resolve quando o codificador
 * começa; no iOS abre o seletor de transmissão (o usuário toca em "Iniciar transmissão").
 * `maxWidth` limita a maior aresta da imagem (0 = tamanho da tela).
 */
export async function startDeviceCapture(maxWidth = 0, audio = true, excludePackages: string[] = []): Promise<CaptureResult> {
  if (!isMobile) throw new Error("Só um celular transmite a tela dele.");
  captureNotice.value = null;
  try {
    let result: CaptureResult;
    if (isIos) {
      const endpoint = await invoke<{ port: number; token: string }>("capture_endpoint");
      await invoke(`${CMD}capture`, { on: true, port: endpoint.port, token: endpoint.token });
      result = { width: 0, height: 0, audio: true };
    } else {
      // Prazo: sem ele, um pedido perdido no Android deixava a transmissão em "Preparando…" para sempre.
      result = await Promise.race([
        // (v0.6.0) `excludePackages`: apps de conversa fora do som (Android `excludeUid`).
        invoke<CaptureResult>(`${CMD}capture`, { on: true, audio, maxWidth, excludePackages }),
        new Promise<never>((_, reject) =>
          setTimeout(() => reject(new Error("A captura de tela não começou em 60 s. Tente transmitir de novo.")), CAPTURE_TIMEOUT_MS),
        ),
      ]);
    }
    if (audio && result.audio && excludePackages.length && result.excluded) {
      captureNotice.value = `Som: ${result.excluded} app(s) de conversa ficaram fora da transmissão. Chamadas de voz nunca vão.`;
    }
    if (audio && !result.audio) {
      captureNotice.value = "Transmitindo sem som: o som interno precisa do Android 10 ou mais novo e da permissão de gravação.";
    }
    return result;
  } catch (e) {
    throw new Error(errorMessage(e));
  }
}

/** Para a captura (o Rust também a encerra sozinho quando a transmissão termina). */
export async function stopDeviceCapture(): Promise<void> {
  if (!isMobile) return;
  await invoke(`${CMD}capture`, { on: false }).catch(() => {});
}

/**
 * Estado do executor de toques. Com `open`, leva o usuário à tela de Acessibilidade do sistema,
 * onde ele liga "Play Together Anywhere (toques)".
 */
export async function refreshAccess(open = false): Promise<AccessState> {
  if (!isMobile) return access.value;
  try {
    access.value = await invoke<AccessState>(`${CMD}access`, { open });
  } catch {
    access.value = { supported: false, enabled: false, capturing: false };
  }
  return access.value;
}
