/**
 * (v0.5.3) Regras do Remote Play no celular, sem Vue nem Tauri, para serem testadas no Node
 * (tests/remote-play.test.mjs).
 *
 * - Perfis de bitrate/latência do menu rápido.
 * - Ordem de preferência dos codecs de vídeo (decodificação por hardware: HEVC/H.265, depois H.264).
 * - Opacidade dos botões virtuais.
 * - Pacotes de entrada para o canal "input" da transmissão.
 * - Gesto de abrir o menu pela borda da tela e o nível do indicador de latência.
 */

export type ProfileId = "competitive" | "balanced" | "saver";

export interface StreamProfile {
  id: ProfileId;
  label: string;
  hint: string;
  /**
   * Espera no buffer de recepção, em ms (`RTCRtpReceiver.jitterBufferTarget`). 0 = o mínimo
   * possível (mesmo comportamento do player do PC).
   */
  jitterMs: number;
  /** Limite de taxa de vídeo pedido ao PC, em bit/s. `null` = a taxa da rota (LAN ou Internet). */
  maxBitrate: number | null;
}

export const PROFILES: readonly StreamProfile[] = [
  {
    id: "competitive",
    label: "⚡ Latência mínima",
    hint: "Taxa máxima da rota e nenhum buffer extra. Melhor na mesma rede (Wi-Fi 5 GHz ou cabo no PC).",
    jitterMs: 0,
    maxBitrate: null,
  },
  {
    id: "balanced",
    label: "⚖️ Equilibrado",
    hint: "Até 10 Mbit/s e 40 ms de buffer: menos engasgos no Wi-Fi comum.",
    jitterMs: 40,
    maxBitrate: 10_000_000,
  },
  {
    id: "saver",
    label: "📶 Rede fraca",
    hint: "Até 4 Mbit/s e 120 ms de buffer: para 4G/5G ou Wi-Fi longe do roteador.",
    jitterMs: 120,
    maxBitrate: 4_000_000,
  },
];

export const DEFAULT_PROFILE: ProfileId = "competitive";

export function profileById(id: unknown): StreamProfile {
  return PROFILES.find((p) => p.id === id) ?? PROFILES.find((p) => p.id === DEFAULT_PROFILE)!;
}

/**
 * Pedido de limite de taxa enviado como texto no canal "input" (lido por `parse_control` em
 * src-tauri/src/stream/sender.rs). PCs de versões antigas ignoram a mensagem.
 */
export function bitrateRequest(profile: StreamProfile): string {
  return JSON.stringify({ type: "maxBitrate", bps: profile.maxBitrate });
}

// ------------------------------------------------------------------ opacidade dos botões

export const OPACITY_MIN = 0.15;
export const OPACITY_MAX = 1;
export const OPACITY_DEFAULT = 0.55;

/** Opacidade válida (o valor vem do localStorage ou do controle deslizante). */
export function clampOpacity(v: unknown): number {
  const n = typeof v === "string" && v.trim() !== "" ? Number(v) : v;
  if (typeof n !== "number" || !Number.isFinite(n)) return OPACITY_DEFAULT;
  return Math.round(Math.min(OPACITY_MAX, Math.max(OPACITY_MIN, n)) * 100) / 100;
}

// ------------------------------------------------------------------ codecs

interface CodecLike {
  mimeType: string;
  sdpFmtpLine?: string;
}

function codecRank(c: CodecLike): number {
  const mime = c.mimeType.toLowerCase();
  if (mime === "video/h265" || mime === "video/hevc") return 0;
  if (mime === "video/h264") return /packetization-mode=1/.test(c.sdpFmtpLine ?? "") ? 1 : 2;
  // VP8, VP9, AV1 e os auxiliares (rtx, red, ulpfec) mantêm a ordem original, depois dos de hardware.
  return 3;
}

/**
 * Ordem de preferência para `RTCRtpTransceiver.setCodecPreferences`: HEVC/H.265 primeiro, depois
 * H.264 (que celulares e PCs decodificam por hardware), depois o resto, sem descartar nenhum
 * (rtx/red/fec continuam). A ordem é estável dentro de cada grupo. O codec final é o que o PC
 * oferecer: o transmissor do Desktop envia H.264.
 */
export function orderVideoCodecs<T extends CodecLike>(codecs: readonly T[]): T[] {
  return codecs
    .map((c, i) => ({ c, i, r: codecRank(c) }))
    .sort((a, b) => a.r - b.r || a.i - b.i)
    .map((x) => x.c);
}

// ------------------------------------------------------------------ entrada

/** Cópia do pacote de 16 bytes com outro número de sequência (bytes 14 e 15, little-endian). */
export function withSeq(packet: Uint8Array, seq: number): Uint8Array {
  if (packet.length !== 16) throw new Error("pacote de entrada inválido");
  const out = new Uint8Array(packet);
  out[14] = seq & 0xff;
  out[15] = (seq >> 8) & 0xff;
  return out;
}

/** Pacote do evento `native-pad-input` (números vindos do Rust). Fora do formato = `null`. */
export function nativePacket(raw: unknown): Uint8Array | null {
  if (!Array.isArray(raw) || raw.length !== 16) return null;
  if (!raw.every((b) => Number.isInteger(b) && b >= 0 && b <= 255)) return null;
  return Uint8Array.from(raw as number[]);
}

// ------------------------------------------------------------------ gesto e indicador

/** Largura da faixa na borda direita onde o gesto de abrir o menu começa, em px. */
export const EDGE_ZONE_PX = 24;
/** Quanto o dedo precisa andar para a esquerda, em px. */
export const EDGE_SWIPE_PX = 56;

/** O dedo começou na borda direita e foi para dentro da tela o bastante (e mais na horizontal). */
export function isEdgeSwipe(startX: number, startY: number, x: number, y: number, width: number): boolean {
  if (![startX, startY, x, y, width].every(Number.isFinite)) return false;
  if (startX < width - EDGE_ZONE_PX) return false;
  const dx = startX - x;
  return dx >= EDGE_SWIPE_PX && dx > Math.abs(y - startY);
}

export type LatencyLevel = "good" | "fair" | "poor" | "unknown";

/** Cor do indicador: até 40 ms bom, até 80 ms aceitável, acima disso ruim. */
export function latencyLevel(ms: number | null | undefined): LatencyLevel {
  if (typeof ms !== "number" || !Number.isFinite(ms)) return "unknown";
  if (ms <= 40) return "good";
  if (ms <= 80) return "fair";
  return "poor";
}
