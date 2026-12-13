import { onMounted, onUnmounted, ref, type Ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { StreamIncoming, ViewerOffer } from "../types";
import { inputMessage, preferStereoOpus, readMetrics, type StatsCursor, type StreamMetrics } from "./streamMetrics";
import { streamRetry, streamViewerActive } from "./useStream";
import { orderVideoCodecs } from "./remotePlay";

/**
 * (v0.5.3) Receptor WebRTC do Remote Play no celular.
 *
 * Mesmo fluxo do player do PC (src/components/StreamPlayer.vue), que continua intacto:
 * `stream_viewer_offer` → resposta → `stream_viewer_answer`, com o mesmo transmissor do Desktop
 * (H.264 + Opus estéreo, canal "input" sem retransmissão). Diferenças, só no celular:
 *
 * - Codecs na ordem HEVC/H.265 → H.264 → resto (`setCodecPreferences`). A WebView decodifica
 *   H.264 e HEVC por hardware (MediaCodec no Android, VideoToolbox no iOS) quando o aparelho tem.
 * - O buffer de recepção segue o perfil escolhido (0 ms em "Latência mínima").
 * - Som: se a WebView bloquear o áudio sem toque, a imagem começa sem som e aparece "Ativar som".
 * - Reconexão automática (5 tentativas) e detecção de imagem congelada, iguais às do PC.
 */

const GATHER_TIMEOUT_MS = 5000;
const MAX_AUTO_RETRIES = 5;
const DISCONNECTED_GRACE_MS = 6000;
const FROZEN_MS = 8000;

export interface ReceiverOptions {
  incoming: () => StreamIncoming;
  video: Ref<HTMLVideoElement | null>;
  /** Espera no buffer de recepção, em ms (perfil atual). */
  jitterMs: () => number;
  /** O som do jogo está ligado nas preferências. */
  audio: () => boolean;
  /** O canal "input" abriu (manda o perfil e o estado da manete). */
  onInputOpen?: () => void;
  /** Logo antes de fechar a conexão: hora de soltar todos os botões. */
  beforeClose?: () => void;
  /** O receptor fechou (saiu, ou um receptor novo vai abrir com a reconexão). */
  onClosed: () => void;
}

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

type TunableReceiver = RTCRtpReceiver & { jitterBufferTarget?: number | null; playoutDelayHint?: number | null };

export function useStreamReceiver(o: ReceiverOptions) {
  const phase = ref<"connecting" | "playing" | "failed">("connecting");
  const message = ref<string | null>(null);
  const metrics = ref<StreamMetrics | null>(null);
  /** O som está ligado, mas a WebView só libera depois de um toque. */
  const soundBlocked = ref(false);

  let pc: RTCPeerConnection | null = null;
  let input: RTCDataChannel | null = null;
  let statsTimer: ReturnType<typeof setInterval> | undefined;
  let disconnectTimer: ReturnType<typeof setTimeout> | undefined;
  let cursor: StatsCursor | null = null;
  let lastFrames = -1;
  let lastFrameAt = 0;
  let closed = false;
  const receivers: TunableReceiver[] = [];

  /**
   * Aplica o buffer do perfil a todas as trilhas. (v0.5.4) Desde que o PC manda o vídeo e o som
   * em grupos separados, a imagem não espera mais o buffer do som (sem lip sync).
   */
  function applyJitter(): void {
    const ms = Math.max(0, o.jitterMs());
    for (const r of receivers) {
      try {
        r.jitterBufferTarget = ms;
      } catch {
        /* propriedade ausente em versões antigas */
      }
      try {
        r.playoutDelayHint = ms / 1000;
      } catch {
        /* idem */
      }
    }
  }

  /** Decodificação por hardware primeiro: HEVC/H.265, depois H.264. */
  function preferHardwareCodecs(conn: RTCPeerConnection): void {
    const caps = typeof RTCRtpReceiver !== "undefined" ? RTCRtpReceiver.getCapabilities?.("video") : null;
    if (!caps?.codecs?.length) return;
    const ordered = orderVideoCodecs(caps.codecs);
    for (const t of conn.getTransceivers()) {
      if (t.receiver.track?.kind !== "video" || typeof t.setCodecPreferences !== "function") continue;
      try {
        t.setCodecPreferences(ordered);
      } catch {
        // Lista recusada pela WebView: fica a ordem padrão (H.264 continua sendo negociado).
      }
    }
  }

  async function play(): Promise<void> {
    const v = o.video.value;
    if (!v) return;
    v.muted = !o.audio();
    try {
      await v.play();
      soundBlocked.value = false;
    } catch {
      // Política de reprodução automática: começa sem som e pede um toque para ligar.
      v.muted = true;
      try {
        await v.play();
      } catch {
        /* sem imagem até o próximo toque */
      }
      soundBlocked.value = o.audio();
    }
  }

  /** Liga ou desliga o som do jogo (menu rápido). Chamado a partir de um toque. */
  function setAudio(on: boolean): void {
    const v = o.video.value;
    if (!v) return;
    if (on) void play();
    else {
      v.muted = true;
      soundBlocked.value = false;
    }
  }

  function inputOpen(): boolean {
    return input?.readyState === "open";
  }

  /** Envia um pacote de 16 bytes pela manete 0 do canal "input". */
  function sendPacket(packet: Uint8Array): boolean {
    return sendPacketAt(0, packet);
  }

  /** (v0.5.4) Envia pela manete `index` (4 a 7: celulares repassados por este aparelho). */
  function sendPacketAt(index: number, packet: Uint8Array): boolean {
    if (!input || input.readyState !== "open") return false;
    try {
      input.send(inputMessage(index, packet));
      return true;
    } catch {
      return false;
    }
  }

  /** Envia um pedido em texto (perfil de taxa) pelo canal "input". */
  function sendText(text: string): boolean {
    if (!input || input.readyState !== "open") return false;
    try {
      input.send(text);
      return true;
    } catch {
      return false;
    }
  }

  async function updateStats(): Promise<void> {
    if (!pc) return;
    try {
      const report = await pc.getStats();
      const r = readMetrics(report.values() as Iterable<Record<string, unknown> & { type: string; id: string }>, cursor);
      cursor = r.cursor;
      metrics.value = r.metrics;
      // O PC reenvia o último quadro a cada 1 s mesmo com a imagem parada: 8 s sem quadro = travou.
      if (phase.value === "playing") {
        const frames = r.cursor.framesDecoded;
        if (frames !== lastFrames) {
          lastFrames = frames;
          lastFrameAt = performance.now();
        } else if (performance.now() - lastFrameAt > FROZEN_MS) {
          void autoReconnect("A imagem parou de chegar.");
        }
      } else {
        lastFrames = -1;
      }
    } catch {
      // A conexão pode ter fechado entre uma leitura e outra.
    }
  }

  async function waitForIce(conn: RTCPeerConnection): Promise<void> {
    if (conn.iceGatheringState === "complete") return;
    await new Promise<void>((resolve) => {
      const done = () => {
        if (conn.iceGatheringState === "complete") {
          conn.removeEventListener("icegatheringstatechange", done);
          resolve();
        }
      };
      conn.addEventListener("icegatheringstatechange", done);
      setTimeout(resolve, GATHER_TIMEOUT_MS);
    });
  }

  async function connect(): Promise<void> {
    const sid = o.incoming().sid;
    const offer = await invoke<ViewerOffer>("stream_viewer_offer", { sid });
    if (closed) return;
    const conn = new RTCPeerConnection({ iceServers: offer.iceServers });
    pc = conn;
    const stream = new MediaStream();

    conn.ontrack = (e) => {
      stream.addTrack(e.track);
      receivers.push(e.receiver as TunableReceiver);
      applyJitter();
      const v = o.video.value;
      if (v && v.srcObject !== stream) {
        v.srcObject = stream;
        void play();
      }
    };
    conn.ondatachannel = (e) => {
      if (e.channel.label !== "input") return;
      input = e.channel;
      input.binaryType = "arraybuffer";
      input.onopen = () => o.onInputOpen?.();
      if (input.readyState === "open") o.onInputOpen?.();
    };
    conn.onconnectionstatechange = () => {
      if (conn.connectionState === "connected") {
        clearTimeout(disconnectTimer);
        phase.value = "playing";
        message.value = null;
        streamRetry.count = 0;
        lastFrames = -1;
      } else if (conn.connectionState === "failed") {
        clearTimeout(disconnectTimer);
        void autoReconnect("A conexão caiu.").then((started) => {
          if (started || closed) return;
          phase.value = "failed";
          message.value =
            "A conexão com o PC falhou. Confira se o celular e o PC estão na mesma rede, ou configure um servidor TURN no PC.";
        });
      } else if (conn.connectionState === "disconnected") {
        message.value = "Conexão instável… tentando recuperar.";
        clearTimeout(disconnectTimer);
        disconnectTimer = setTimeout(() => {
          if (pc === conn && conn.connectionState !== "connected") void autoReconnect("A conexão ficou instável.");
        }, DISCONNECTED_GRACE_MS);
      }
    };

    await conn.setRemoteDescription({ type: "offer", sdp: offer.sdp });
    preferHardwareCodecs(conn);
    const answer = await conn.createAnswer();
    await conn.setLocalDescription({ type: "answer", sdp: preferStereoOpus(answer.sdp ?? "") });
    await waitForIce(conn);
    if (closed) return;
    await invoke("stream_viewer_answer", { sid, sdp: conn.localDescription?.sdp ?? "" });
  }

  function cleanup(): void {
    clearInterval(statsTimer);
    clearTimeout(disconnectTimer);
    o.beforeClose?.();
    input = null;
    pc?.close();
    pc = null;
    receivers.length = 0;
    streamViewerActive.value = false;
  }

  /** "Encerrar stream": fecha a conexão. Dá para voltar pelo painel enquanto o PC transmitir. */
  async function leave(): Promise<void> {
    if (closed) return;
    closed = true;
    streamRetry.count = 0;
    cleanup();
    try {
      await invoke("stream_viewer_leave", { sid: o.incoming().sid });
    } catch {
      // Já fechada do outro lado.
    }
    o.onClosed();
  }

  /** Pede uma conexão nova ao PC; o Remote Play abre de novo sozinho com a oferta nova. */
  async function reconnect(): Promise<void> {
    if (closed) return;
    closed = true;
    cleanup();
    try {
      await invoke("stream_viewer_rejoin", { sid: o.incoming().sid });
    } catch (e) {
      message.value = errorMessage(e);
    }
    o.onClosed();
  }

  async function autoReconnect(why: string): Promise<boolean> {
    if (closed) return false;
    const sid = o.incoming().sid;
    if (streamRetry.sid !== sid) {
      streamRetry.sid = sid;
      streamRetry.count = 0;
    }
    if (streamRetry.count >= MAX_AUTO_RETRIES) return false;
    streamRetry.count++;
    message.value = `${why} Reconectando (${streamRetry.count}/${MAX_AUTO_RETRIES})…`;
    await reconnect();
    return true;
  }

  onMounted(async () => {
    streamViewerActive.value = true;
    statsTimer = setInterval(() => void updateStats(), 1000);
    try {
      await connect();
    } catch (e) {
      phase.value = "failed";
      message.value = errorMessage(e);
    }
  });

  onUnmounted(() => {
    if (!closed) {
      closed = true;
      cleanup();
    }
  });

  return {
    phase,
    message,
    metrics,
    soundBlocked,
    inputOpen,
    sendPacket,
    sendPacketAt,
    sendText,
    applyJitter,
    setAudio,
    play,
    leave,
    reconnect,
  };
}
