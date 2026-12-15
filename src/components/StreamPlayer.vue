<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { StreamIncoming, ViewerOffer } from "../types";
import { buildPacket, samePacket } from "../composables/friendPacket";
import {
  inputMessage,
  preferStereoOpus,
  readMetrics,
  routeLabel,
  type StatsCursor,
  type StreamMetrics,
} from "../composables/streamMetrics";
import { streamRetry, streamViewerActive } from "../composables/useStream";
import { PadSlots } from "../composables/padSlots";
import { useRelay } from "../composables/useRelay";
import { MousePointer, normalize, parseCaps } from "../composables/pointerMap";

/**
 * `minimized`: o player fica escondido, mas a conexão continua aberta (Esc).
 * Ao voltar, a imagem reaparece na hora, sem reconectar.
 */
const props = defineProps<{ incoming: StreamIncoming; minimized: boolean }>();
const emit = defineEmits<{ minimize: []; left: [] }>();

const METRICS_KEY = "pta.stream.metrics";
const INPUT_POLL_MS = 8;
/** Reenvia o estado mesmo sem mudança: o canal "input" não retransmite pacotes perdidos. */
const INPUT_HEARTBEAT_MS = 100;
const GATHER_TIMEOUT_MS = 5000;
/** (v0.4.3) Reconexões automáticas seguidas antes de pedir ajuda ao usuário. */
const MAX_AUTO_RETRIES = 5;
/** Conexão "instável" (disconnected) por mais que isto vira reconexão automática. */
const DISCONNECTED_GRACE_MS = 6000;
/** Sem nenhum quadro novo por este tempo (o host reenvia a imagem parada a cada 1 s) = travou. */
const FROZEN_MS = 8000;

const video = ref<HTMLVideoElement | null>(null);
const phase = ref<"connecting" | "playing" | "failed">("connecting");
const message = ref<string | null>(null);
const showMetrics = ref(localStorage.getItem(METRICS_KEY) === "1");
const metrics = ref<StreamMetrics | null>(null);
const pads = ref(0);
const needsClick = ref(false);
const controlsVisible = ref(true);
/**
 * (v0.5.5) O celular que transmite permitiu que o mouse toque a tela dele (aviso `caps` no canal
 * "input", reenviado a cada 1 s desde a v0.5.6). `touchOn` é a escolha de quem assiste de usar o mouse assim.
 */
const touchAllowed = ref(false);
const touchOn = ref(false);
const touchLayer = ref<HTMLElement | null>(null);
let lastCapsAt = 0;
/** Sem aviso por este tempo (celular fechou, perdeu a permissão ou a rede), o mouse é desligado. */
const CAPS_TIMEOUT_MS = 6500;
/** (v0.5.5) Cliques enviados ao celular (mostrado no canto, para saber se o PC está mandando). */
const clicksSent = ref(0);
const mouse = new MousePointer((text) => {
  if (input?.readyState !== "open") return;
  input.send(text);
  if (text.includes('"down"')) clicksSent.value++;
});

let pc: RTCPeerConnection | null = null;
let input: RTCDataChannel | null = null;
let statsTimer: ReturnType<typeof setInterval> | undefined;
let inputTimer: ReturnType<typeof setInterval> | undefined;
let hideTimer: ReturnType<typeof setTimeout> | undefined;
let disconnectTimer: ReturnType<typeof setTimeout> | undefined;
let lastFrames = -1;
let lastFrameAt = 0;
let cursor: StatsCursor | null = null;
let closed = false;
let seq = 0;
const lastPacket: (Uint8Array | null)[] = [null, null, null, null];
const lastSent = [0, 0, 0, 0];
/** Posição (P1 a P4) de cada manete, estável enquanto ela estiver ligada (v0.4.3). */
const padSlots = new PadSlots(4);
/**
 * (v0.5.4) Celulares pareados neste PC (página do controle) jogam junto, pelas manetes 4 a 7.
 * Antes isso só funcionava porque o controle virtual do celular reaparecia na Gamepad API.
 */
const relay = useRelay();
const relayed = ref(0);

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

/** (v0.5.5) Liga/desliga o controle pelo mouse. Perder a permissão solta o dedo e desliga. */
function setTouchAllowed(on: boolean): void {
  if (touchAllowed.value === on) return;
  touchAllowed.value = on;
  // O dono do celular liberou: o mouse já começa tocando a tela (o botão na barra desliga).
  // Antes dependia de achar o botão na barra, que some sozinha depois de 2,5 s.
  if (on) touchOn.value = true;
  if (!on) {
    mouse.cancel();
    touchOn.value = false;
  }
}

function toggleTouch(): void {
  if (!touchAllowed.value) return;
  touchOn.value = !touchOn.value;
  if (!touchOn.value) mouse.cancel();
}

/** Posição do mouse sobre a imagem (0 a 1), sem as faixas pretas. `hold` limita ao borde ao arrastar para fora. */
function toNorm(e: MouseEvent, hold = false): { x: number; y: number } | null {
  const v = video.value;
  const layer = touchLayer.value;
  if (!v || !layer) return null;
  return normalize(e.clientX, e.clientY, layer.getBoundingClientRect(), v.videoWidth, v.videoHeight, hold);
}

function onTouchDown(e: PointerEvent): void {
  if (e.button !== 0) return; // só o botão esquerdo é o dedo
  const p = toNorm(e);
  if (!p) return; // clique numa faixa preta
  e.preventDefault();
  touchLayer.value?.setPointerCapture(e.pointerId);
  // Mouse não tem pressão; caneta e tela touch do PC têm.
  mouse.down(p, performance.now(), e.pointerType === "mouse" || e.pressure === 0 ? 1 : e.pressure);
}

function onTouchMove(e: PointerEvent): void {
  if (!mouse.isDown) return;
  const p = toNorm(e, true);
  if (p) mouse.move(p, performance.now());
}

function onTouchUp(e: PointerEvent): void {
  if (!mouse.isDown) return;
  const p = toNorm(e, true);
  if (p) mouse.up(p);
  else mouse.cancel();
}

function onTouchWheel(e: WheelEvent): void {
  const p = toNorm(e);
  if (!p) return;
  e.preventDefault();
  mouse.wheel(p, e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY);
}

function toggleMetrics(): void {
  showMetrics.value = !showMetrics.value;
  localStorage.setItem(METRICS_KEY, showMetrics.value ? "1" : "0");
}

function poke(): void {
  controlsVisible.value = true;
  clearTimeout(hideTimer);
  hideTimer = setTimeout(() => (controlsVisible.value = false), 2500);
}

function onKey(e: KeyboardEvent): void {
  if (props.minimized) return;
  if (e.key === "Escape") {
    // Esc só minimiza: sair de verdade é o botão "Sair da transmissão".
    e.preventDefault();
    emit("minimize");
  } else if (e.key === "F2") {
    e.preventDefault();
    toggleMetrics();
  }
}

/** Manetes com layout padrão ligadas a este PC (a posição P1 a P4 é decidida por `padSlots`). */
function localPads(): Gamepad[] {
  const list: Gamepad[] = [];
  for (const gp of navigator.getGamepads?.() ?? []) {
    if (gp && gp.connected && gp.mapping === "standard") list.push(gp);
  }
  return list;
}

/** Manda um pacote neutro para cada manete que estava ativa (solta botões e alavancas). */
function releaseInputs(): void {
  // (v0.5.5) Nenhum toque do mouse fica preso na tela do celular.
  mouse.cancel();
  // (v0.5.4) Os celulares repassados voltam para este PC (controle virtual local).
  const relayRelease = relay.stop();
  relayed.value = 0;
  if (input?.readyState !== "open") return;
  for (let i = 0; i < 4; i++) {
    // Neutro, mas ainda marcado como manete física (senão o PC do amigo mostra "toque").
    if (lastPacket[i]) input.send(inputMessage(i, buildPacket(null, seq++, true)));
    lastPacket[i] = null;
  }
  for (const r of relayRelease) input.send(inputMessage(r.index, r.packet));
}

function sendInputs(): void {
  // Minimizado, as manetes não vão para o jogo (o personagem fica parado).
  if (!input || input.readyState !== "open" || props.minimized) return;
  mouse.keepAlive(performance.now());
  const found = localPads();
  pads.value = found.length;
  const list = padSlots.assign(found);
  const now = performance.now();
  for (let i = 0; i < 4; i++) {
    const gp = list[i] ?? null;
    // Manete desligada: manda um pacote neutro uma vez para soltar os botões.
    if (!gp && !lastPacket[i]) continue;
    const packet = buildPacket(gp, seq++, true);
    const changed = !samePacket(lastPacket[i], packet);
    if (!changed && now - lastSent[i] < INPUT_HEARTBEAT_MS) continue;
    input.send(inputMessage(i, packet));
    lastSent[i] = now;
    lastPacket[i] = gp ? packet : null;
  }
  for (const r of relay.buffer.due(now)) input.send(inputMessage(r.index, r.packet));
  relayed.value = relay.buffer.size;
}

async function updateStats(): Promise<void> {
  if (touchAllowed.value && performance.now() - lastCapsAt > CAPS_TIMEOUT_MS) setTouchAllowed(false);
  if (!pc) return;
  try {
    const report = await pc.getStats();
    const r = readMetrics(report.values() as Iterable<Record<string, unknown> & { type: string; id: string }>, cursor);
    cursor = r.cursor;
    metrics.value = r.metrics;
    // Imagem congelada com a conexão "viva": o host reenvia o último quadro a cada 1 s mesmo
    // com a tela parada, então 8 s sem quadro novo é falha de verdade. Reconecta sozinho.
    if (phase.value === "playing" && !props.minimized) {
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

async function play(): Promise<void> {
  try {
    await video.value?.play();
    needsClick.value = false;
  } catch {
    // Política de reprodução automática: precisa de um clique para liberar o som.
    needsClick.value = true;
  }
}

async function connect(): Promise<void> {
  const offer = await invoke<ViewerOffer>("stream_viewer_offer", { sid: props.incoming.sid });
  if (closed) return;
  const conn = new RTCPeerConnection({ iceServers: offer.iceServers });
  pc = conn;
  const stream = new MediaStream();

  conn.ontrack = (e) => {
    stream.addTrack(e.track);
    // Menor atraso possível no buffer de recepção (Chromium/WebView2).
    const r = e.receiver as RTCRtpReceiver & { jitterBufferTarget?: number; playoutDelayHint?: number };
    try {
      r.jitterBufferTarget = 0;
    } catch {
      /* propriedade ausente em versões antigas */
    }
    try {
      r.playoutDelayHint = 0;
    } catch {
      /* idem */
    }
    if (video.value && video.value.srcObject !== stream) {
      video.value.srcObject = stream;
      void play();
    }
  };
  conn.ondatachannel = (e) => {
    if (e.channel.label === "input") {
      input = e.channel;
      input.binaryType = "arraybuffer";
      input.onmessage = (m) => {
        const caps = parseCaps(m.data);
        if (!caps) return;
        lastCapsAt = performance.now();
        setTouchAllowed(caps.touch);
      };
    }
  };
  conn.onconnectionstatechange = () => {
    if (conn.connectionState === "connected") {
      clearTimeout(disconnectTimer);
      phase.value = "playing";
      message.value = null;
      streamRetry.count = 0; // voltou: zera as tentativas
      lastFrames = -1;
    } else if (conn.connectionState === "failed") {
      clearTimeout(disconnectTimer);
      // Primeiro tenta voltar sozinho; só mostra o erro quando as tentativas acabam.
      void autoReconnect("A conexão caiu.").then((started) => {
        if (started || closed) return;
        phase.value = "failed";
        message.value = "A conexão com o PC do amigo falhou. Se vocês estão em redes diferentes, pode ser preciso um servidor TURN.";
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
  const answer = await conn.createAnswer();
  await conn.setLocalDescription({ type: "answer", sdp: preferStereoOpus(answer.sdp ?? "") });
  await waitForIce(conn);
  if (closed) return;
  await invoke("stream_viewer_answer", { sid: props.incoming.sid, sdp: conn.localDescription?.sdp ?? "" });
}

function setFullscreen(on: boolean): void {
  void getCurrentWindow()
    .setFullscreen(on)
    .catch(() => {});
}

function cleanup(): void {
  clearInterval(statsTimer);
  clearInterval(inputTimer);
  clearTimeout(disconnectTimer);
  clearTimeout(hideTimer);
  window.removeEventListener("keydown", onKey);
  // Solta todos os botões antes de fechar.
  releaseInputs();
  input = null;
  pc?.close();
  pc = null;
  streamViewerActive.value = false;
  setFullscreen(false);
}

/** "Sair da transmissão": fecha a conexão. Dá para voltar pelo painel enquanto o amigo transmitir. */
async function leave(): Promise<void> {
  if (closed) return;
  closed = true;
  streamRetry.count = 0;
  cleanup();
  try {
    await invoke("stream_viewer_leave", { sid: props.incoming.sid });
  } catch {
    // Já fechada do outro lado.
  }
  emit("left");
}

/**
 * (v0.4.3) Reconexão automática: a mesma coisa de "Reconectar", sem o usuário clicar. Limitada a
 * `MAX_AUTO_RETRIES` seguidas por transmissão, para não ficar em laço se o amigo realmente sumiu.
 * Devolve `true` se começou a reconectar.
 */
async function autoReconnect(why: string): Promise<boolean> {
  if (closed) return false;
  if (streamRetry.sid !== props.incoming.sid) {
    streamRetry.sid = props.incoming.sid;
    streamRetry.count = 0;
  }
  if (streamRetry.count >= MAX_AUTO_RETRIES) return false;
  streamRetry.count++;
  message.value = `${why} Reconectando (${streamRetry.count}/${MAX_AUTO_RETRIES})…`;
  await reconnect();
  return true;
}

/** Conexão caiu: pede uma conexão nova a quem transmite. O player novo abre sozinho. */
async function reconnect(): Promise<void> {
  if (closed) return;
  closed = true;
  cleanup();
  try {
    await invoke("stream_viewer_rejoin", { sid: props.incoming.sid });
  } catch (e) {
    message.value = errorMessage(e);
  }
  emit("left");
}

// Minimizar (Esc) não fecha a conexão: só esconde o player e solta as manetes.
watch(
  () => props.minimized,
  (min) => {
    if (closed) return;
    if (min) {
      releaseInputs();
      streamViewerActive.value = false;
      setFullscreen(false);
    } else {
      streamViewerActive.value = true;
      setFullscreen(true);
      void relay.start();
      poke();
      void play();
    }
  },
);

onMounted(async () => {
  streamViewerActive.value = !props.minimized;
  window.addEventListener("keydown", onKey);
  poke();
  if (!props.minimized) setFullscreen(true);
  statsTimer = setInterval(() => void updateStats(), 1000);
  inputTimer = setInterval(sendInputs, INPUT_POLL_MS);
  if (!props.minimized) void relay.start();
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

function fmt(v: number | null, unit = ""): string {
  return v === null ? "—" : `${Math.round(v)}${unit}`;
}
</script>

<template>
  <div
    v-show="!minimized"
    class="player"
    :class="{ 'player--idle': !controlsVisible }"
    @mousemove="poke"
    @click="poke"
  >
    <video ref="video" class="player__video" autoplay playsinline></video>

    <div v-if="phase !== 'playing' || message" class="player__status" role="status">
      <p v-if="phase === 'connecting'">Conectando à transmissão de {{ incoming.peer }}…</p>
      <p v-if="message">{{ message }}</p>
      <div v-if="phase === 'failed'" class="player__actions">
        <button class="btn" type="button" @click="reconnect">↻ Reconectar</button>
        <button class="btn btn--ghost" type="button" @click="leave">Fechar</button>
      </div>
    </div>

    <button v-if="needsClick" class="btn player__unmute" type="button" @click="play">🔊 Ativar som</button>

    <!-- (v0.5.5) Sinal fixo de que o mouse está tocando a tela do celular (a barra some sozinha). -->
    <span v-if="touchAllowed && touchOn" class="player__touchbadge" aria-hidden="true">🖱️ mouse na tela · {{ clicksSent }} cliques enviados</span>

    <!-- (v0.5.5) Mouse como dedo na tela do celular transmitido: clique = toque, arrastar = deslizar,
         roda = rolar. Cobre a imagem inteira; a barra de baixo fica por cima e continua clicável. -->
    <div
      v-if="touchAllowed && touchOn"
      ref="touchLayer"
      class="player__touch"
      aria-label="Mouse controlando a tela do celular"
      @pointerdown="onTouchDown"
      @pointermove="onTouchMove"
      @pointerup="onTouchUp"
      @pointercancel="mouse.cancel()"
      @lostpointercapture="mouse.cancel()"
      @wheel="onTouchWheel"
      @contextmenu.prevent
    ></div>

    <div v-if="showMetrics" class="player__metrics" aria-label="Métricas da transmissão">
      <span>{{ fmt(metrics?.fps ?? null) }} FPS</span>
      <span title="Atraso estimado: rede + buffer + decodificação">{{ fmt(metrics?.latencyMs ?? null, " ms") }}</span>
      <span>{{ routeLabel(metrics?.route ?? null) }}</span>
      <span v-if="metrics?.width" class="player__dim">{{ metrics.width }}×{{ metrics.height }}</span>
      <span v-if="metrics?.rttMs !== null && metrics?.rttMs !== undefined" class="player__dim">RTT {{ metrics.rttMs }} ms</span>
      <span v-if="metrics?.lostPackets" class="player__dim">perdas {{ metrics.lostPackets }}</span>
    </div>

    <div class="player__bar">
      <span class="player__who">
        {{ incoming.peer }} · 🎮 {{ pads }} {{ pads === 1 ? "manete" : "manetes" }}
        <template v-if="relayed"> · 📱 {{ relayed }} {{ relayed === 1 ? "celular" : "celulares" }}</template>
      </span>
      <!-- (v0.5.5) Só aparece quando o dono do celular liberou o mouse. -->
      <button
        v-if="touchAllowed"
        class="btn btn--ghost"
        type="button"
        :aria-pressed="touchOn"
        title="Usa o mouse como o dedo na tela do celular: clicar toca, arrastar desliza, a roda rola."
        @click="toggleTouch"
      >
        🖱️ Mouse na tela {{ touchOn ? "(ligado)" : "" }}
      </button>
      <button class="btn btn--ghost" type="button" :aria-pressed="showMetrics" @click="toggleMetrics">
        Métricas (F2)
      </button>
      <button class="btn btn--ghost" type="button" title="Esconde o player sem sair. Volte pelo botão ▶" @click="emit('minimize')">
        Minimizar (Esc)
      </button>
      <button class="btn btn--ghost" type="button" @click="leave">Sair da transmissão</button>
    </div>
  </div>
</template>

<style scoped>
.player {
  position: fixed;
  inset: 0;
  z-index: 100;
  background: #000;
  color: #fff;
}

.player--idle {
  cursor: none;
}

.player__video {
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: #000;
}

.player__status {
  position: absolute;
  inset: 0;
  display: grid;
  place-content: center;
  gap: var(--space-3);
  text-align: center;
  pointer-events: none;
}

.player__actions {
  display: flex;
  gap: var(--space-3);
  justify-content: center;
  pointer-events: auto;
}

.player__unmute {
  position: absolute;
  bottom: var(--space-6, 48px);
  left: 50%;
  transform: translateX(-50%);
}

/* Discretas: texto pequeno, semitransparente, no canto. */
.player__metrics {
  position: absolute;
  top: var(--space-2);
  left: var(--space-2);
  display: flex;
  gap: var(--space-3);
  padding: 2px var(--space-2);
  font-family: var(--font-mono);
  font-size: 12px;
  background: rgba(0, 0, 0, 0.45);
  color: rgba(255, 255, 255, 0.85);
  pointer-events: none;
}

.player__dim {
  color: rgba(255, 255, 255, 0.55);
}

.player__touchbadge {
  position: absolute;
  top: var(--space-2);
  right: var(--space-2);
  z-index: 3;
  padding: 2px var(--space-2);
  font-size: 12px;
  color: rgba(255, 255, 255, 0.85);
  background: rgba(0, 0, 0, 0.45);
  pointer-events: none;
}

.player__touch {
  position: absolute;
  inset: 0;
  z-index: 1;
  cursor: crosshair;
  /* O navegador não pode rolar nem dar zoom por baixo: tudo vai para o celular. */
  touch-action: none;
  user-select: none;
}

.player--idle .player__touch {
  cursor: crosshair;
}

.player__bar {
  z-index: 2;
  position: absolute;
  right: var(--space-3);
  bottom: var(--space-3);
  left: var(--space-3);
  display: flex;
  gap: var(--space-3);
  align-items: center;
  justify-content: flex-end;
  transition: opacity 0.3s;
}

.player--idle .player__bar {
  opacity: 0;
  pointer-events: none;
}

.player__who {
  margin-right: auto;
  font-size: var(--text-sm);
  color: rgba(255, 255, 255, 0.75);
}

.player__bar .btn--ghost {
  color: #fff;
  background: rgba(0, 0, 0, 0.5);
}
</style>
