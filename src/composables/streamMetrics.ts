/**
 * Métricas do player de transmissão, calculadas a partir de `RTCPeerConnection.getStats()`.
 * Sem dependência do Vue, para poder ser testado no Node.
 */

export type StreamRoute = "lan" | "internet" | "relay";

export interface StreamMetrics {
  /** Quadros exibidos por segundo. */
  fps: number | null;
  /** Ida e volta da rede, em ms. */
  rttMs: number | null;
  /**
   * Atraso estimado entre a tela de quem transmite e a sua: metade da ida e
   * volta + espera no buffer de recepção + decodificação. Não inclui a
   * captura e a codificação no outro PC (alguns ms com GPU).
   */
  latencyMs: number | null;
  route: StreamRoute | null;
  /** Resolução recebida. */
  width: number | null;
  height: number | null;
  /** Pacotes de vídeo perdidos desde a última leitura. */
  lostPackets: number;
  /** (v0.5.3) Codec de vídeo recebido, por exemplo "H264" ou "H265". */
  codec: string | null;
  /** (v0.5.3) Decodificador usado pelo navegador (por exemplo "MediaCodec" ou "D3D11VideoDecoder"). */
  decoder: string | null;
  /** (v0.5.3) Decodificação por hardware (`powerEfficientDecoder`); `null` se o navegador não informa. */
  hardwareDecoder: boolean | null;
  /**
   * (v0.5.8) Diagnóstico de onde o atraso e a perda de FPS acontecem, por intervalo (a última
   * leitura). `null` na primeira leitura ou se o navegador não informa.
   * - `receivedFps`: quadros que chegaram pela rede. Abaixo do FPS de quem transmite = rede ou PC.
   * - `decodedFps`: quadros decodificados. Abaixo de `receivedFps` = o decodificador não aguenta.
   * - `fps` (acima): quadros exibidos. Abaixo de `decodedFps` = a tela/composição não aguenta.
   */
  receivedFps: number | null;
  decodedFps: number | null;
  /** Quadros descartados pelo player no intervalo (chegaram tarde ou incompletos). */
  droppedFrames: number;
  /** Espera média no buffer de recepção, em ms. */
  bufferMs: number | null;
  /** Tempo médio de decodificação por quadro, em ms. */
  decodeMs: number | null;
}

/** O que guardamos de uma leitura para calcular a próxima (médias por intervalo). */
export interface StatsCursor {
  jitterDelay: number;
  jitterCount: number;
  decodeTime: number;
  framesDecoded: number;
  packetsLost: number;
  /** (v0.5.8) Para as taxas por intervalo do diagnóstico. */
  framesReceived: number;
  framesDropped: number;
  /** Instante da leitura, em ms (`timestamp` do inbound-rtp). 0 se ausente. */
  at: number;
}

type Stat = Record<string, unknown> & { type: string; id: string };

function num(v: unknown): number | null {
  return typeof v === "number" && Number.isFinite(v) ? v : null;
}

/** Endereço de rede local (RFC 1918, link-local, IPv6 local) ou nome mDNS ".local". */
export function isPrivateAddress(addr: string | null | undefined): boolean {
  if (!addr) return false;
  const a = addr.toLowerCase().replace(/^\[|\]$/g, "");
  if (a.endsWith(".local")) return true;
  if (/^10\./.test(a) || /^192\.168\./.test(a) || /^169\.254\./.test(a) || /^127\./.test(a)) return true;
  const m = /^172\.(\d+)\./.exec(a);
  if (m && Number(m[1]) >= 16 && Number(m[1]) <= 31) return true;
  return a.startsWith("fe80:") || a.startsWith("fc") || a.startsWith("fd") || a === "::1";
}

/** Rede local se os dois lados usam endereços locais sem passar por TURN. */
export function classifyRoute(local: Stat | undefined, remote: Stat | undefined): StreamRoute | null {
  if (!local || !remote) return null;
  if (local.candidateType === "relay" || remote.candidateType === "relay") return "relay";
  const la = (local.address ?? local.ip) as string | undefined;
  const ra = (remote.address ?? remote.ip) as string | undefined;
  return isPrivateAddress(la) && isPrivateAddress(ra) ? "lan" : "internet";
}

/** (v0.5.3) "video/H264" → "H264", pela estatística `codec` ligada ao vídeo recebido. */
function codecName(video: Stat | undefined, byId: Map<string, Stat>): string | null {
  const id = video?.codecId;
  const mime = typeof id === "string" ? byId.get(id)?.mimeType : undefined;
  return typeof mime === "string" && mime ? mime.replace(/^video\//i, "") : null;
}

/** Lê uma rodada de estatísticas. `prev` é a rodada anterior (ou null na primeira). */
export function readMetrics(stats: Iterable<Stat>, prev: StatsCursor | null): { metrics: StreamMetrics; cursor: StatsCursor } {
  const byId = new Map<string, Stat>();
  for (const s of stats) byId.set(s.id, s);

  let video: Stat | undefined;
  let pair: Stat | undefined;
  for (const s of byId.values()) {
    if (s.type === "inbound-rtp" && s.kind === "video") video = s;
    if (s.type === "transport" && typeof s.selectedCandidatePairId === "string") {
      pair = byId.get(s.selectedCandidatePairId) ?? pair;
    }
  }
  if (!pair) {
    for (const s of byId.values()) {
      if (s.type === "candidate-pair" && s.state === "succeeded" && (s.nominated || s.selected)) pair = s;
    }
  }

  const cursor: StatsCursor = {
    jitterDelay: num(video?.jitterBufferDelay) ?? 0,
    jitterCount: num(video?.jitterBufferEmittedCount) ?? 0,
    decodeTime: num(video?.totalDecodeTime) ?? 0,
    framesDecoded: num(video?.framesDecoded) ?? 0,
    packetsLost: num(video?.packetsLost) ?? 0,
    framesReceived: num(video?.framesReceived) ?? 0,
    framesDropped: num(video?.framesDropped) ?? 0,
    at: num(video?.timestamp) ?? 0,
  };

  const rtt = num(pair?.currentRoundTripTime);
  const rttMs = rtt === null ? null : rtt * 1000;

  // Médias só do último intervalo, para a métrica reagir rápido.
  let bufferMs: number | null = null;
  let decodeMs: number | null = null;
  if (prev) {
    const dCount = cursor.jitterCount - prev.jitterCount;
    if (dCount > 0) bufferMs = ((cursor.jitterDelay - prev.jitterDelay) / dCount) * 1000;
    const dFrames = cursor.framesDecoded - prev.framesDecoded;
    if (dFrames > 0) decodeMs = ((cursor.decodeTime - prev.decodeTime) / dFrames) * 1000;
  }
  const latencyMs =
    rttMs === null && bufferMs === null ? null : Math.round((rttMs ?? 0) / 2 + (bufferMs ?? 0) + (decodeMs ?? 0));

  // (v0.5.8) Taxas por segundo do último intervalo, pelo relógio das próprias estatísticas.
  const dt = prev && cursor.at > prev.at ? (cursor.at - prev.at) / 1000 : 0;
  const rate = (now: number, before: number): number | null =>
    dt > 0 && now >= before ? Math.round((now - before) / dt) : null;
  const round1 = (v: number | null): number | null => (v === null ? null : Math.round(v * 10) / 10);

  const metrics: StreamMetrics = {
    fps: num(video?.framesPerSecond),
    rttMs: rttMs === null ? null : Math.round(rttMs),
    latencyMs,
    route: pair ? classifyRoute(byId.get(pair.localCandidateId as string), byId.get(pair.remoteCandidateId as string)) : null,
    width: num(video?.frameWidth),
    height: num(video?.frameHeight),
    lostPackets: prev ? Math.max(0, cursor.packetsLost - prev.packetsLost) : 0,
    codec: codecName(video, byId),
    decoder: typeof video?.decoderImplementation === "string" && video.decoderImplementation ? video.decoderImplementation : null,
    hardwareDecoder: typeof video?.powerEfficientDecoder === "boolean" ? video.powerEfficientDecoder : null,
    receivedFps: prev ? rate(cursor.framesReceived, prev.framesReceived) : null,
    decodedFps: prev ? rate(cursor.framesDecoded, prev.framesDecoded) : null,
    droppedFrames: prev ? Math.max(0, cursor.framesDropped - prev.framesDropped) : 0,
    bufferMs: round1(bufferMs),
    decodeMs: round1(decodeMs),
  };
  return { metrics, cursor };
}

/** (v0.5.8) Onde a imagem está perdendo tempo ou quadros, pela leitura atual. */
export type Bottleneck = "decoder" | "display" | "network" | "ok" | "unknown";

/**
 * (v0.5.8) Diagnóstico simples para o menu do Remote Play. A ordem importa: um decodificador que
 * não aguenta também enche o buffer, então ele é conferido antes da rede.
 * - decoder: decodifica menos de 85% dos quadros que chegam, ou leva mais de 16 ms por quadro;
 * - display: exibe menos de 85% dos quadros decodificados (ou descarta quadros);
 * - network: perdeu pacotes, ida e volta acima de 30 ms ou buffer acima de 40 ms;
 * - ok: nada disso. `unknown`: sem dados ainda.
 */
export function bottleneck(m: StreamMetrics | null): Bottleneck {
  if (!m || m.receivedFps === null || m.decodedFps === null) return "unknown";
  if (m.receivedFps > 0 && m.decodedFps < m.receivedFps * 0.85) return "decoder";
  if (m.decodeMs !== null && m.decodeMs > 16) return "decoder";
  if (m.droppedFrames > 0 || (m.fps !== null && m.decodedFps > 0 && m.fps < m.decodedFps * 0.85)) return "display";
  if (m.lostPackets > 0 || (m.rttMs ?? 0) > 30 || (m.bufferMs ?? 0) > 40) return "network";
  return "ok";
}

export function bottleneckText(b: Bottleneck): string {
  switch (b) {
    case "decoder":
      return "O decodificador deste aparelho não está dando conta. Use o perfil 🐢 Aparelho leve (720p).";
    case "display":
      return "Os quadros chegam e são decodificados, mas a tela descarta alguns. Feche outros apps.";
    case "network":
      return "A rede está atrasando ou perdendo pacotes. Use Wi-Fi 5 GHz perto do roteador e o PC no cabo.";
    case "ok":
      return "Rede e decodificação em dia. Se o FPS estiver baixo, o limite está no PC que transmite.";
    default:
      return "Medindo…";
  }
}

/**
 * Maior número de manete no canal "input": 0 a 3 são as manetes deste aparelho e (v0.5.4) 4 a 7
 * os celulares pareados nele e repassados (`MAX_VIEWER_PADS` em src-tauri/src/stream/sender.rs).
 */
export const MAX_PAD_INDEX = 7;

/** Mensagem do canal "input": número da manete (0 a 7) + pacote de 16 bytes. */
// (v0.5.2) Tipo explícito `Uint8Array<ArrayBuffer>`: o TypeScript 5.7+ exige isso para
// `RTCDataChannel.send`. Só o tipo muda; o conteúdo é o mesmo.
export function inputMessage(padIndex: number, packet: Uint8Array): Uint8Array<ArrayBuffer> {
  if (packet.length !== 16 || !Number.isInteger(padIndex) || padIndex < 0 || padIndex > MAX_PAD_INDEX) {
    throw new Error("pacote de entrada inválido");
  }
  const out = new Uint8Array(17);
  out[0] = padIndex;
  out.set(packet, 1);
  return out;
}

/**
 * Pede áudio Opus em estéreo na resposta SDP. Sem `stereo=1` na linha `fmtp`
 * do Opus, o Chromium decodifica a transmissão em mono.
 */
export function preferStereoOpus(sdp: string): string {
  const pts = new Set<string>();
  for (const m of sdp.matchAll(/^a=rtpmap:(\d+) opus\/48000\/2/gim)) pts.add(m[1]);
  if (!pts.size) return sdp;
  return sdp.replace(/^a=fmtp:(\d+) (.*)$/gm, (line, pt: string, params: string) => {
    if (!pts.has(pt) || /(^|;)\s*stereo=/.test(params)) return line;
    return `a=fmtp:${pt} ${params.replace(/\r$/, "")};stereo=1;sprop-stereo=1${params.endsWith("\r") ? "\r" : ""}`;
  });
}

export function routeLabel(route: StreamRoute | null): string {
  switch (route) {
    case "lan":
      return "LAN";
    case "internet":
      return "Internet";
    case "relay":
      return "Internet (TURN)";
    default:
      return "—";
  }
}
