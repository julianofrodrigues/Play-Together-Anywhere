<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import type { StreamIncoming } from "../types";
import TouchController from "../components/mobile/TouchController.vue";
import RemotePlayMenu from "../components/mobile/RemotePlayMenu.vue";
import { buildPacket, samePacket } from "../composables/friendPacket";
import { encodeTouch, neutralLogical, type PadLogical } from "../composables/touchPad";
import { routeLabel } from "../composables/streamMetrics";
import {
  bitrateRequest,
  isEdgeSwipe,
  latencyLevel,
  maxWidthRequest,
  nativePacket,
  profileById,
  profileMaxWidth,
  viewerMaxWidth,
  withSeq,
} from "../composables/remotePlay";
import { useRemotePlaySettings } from "../composables/useRemotePlaySettings";
import { useStreamReceiver } from "../composables/useStreamReceiver";
import { forwardNativePad, setImmersive, setLandscape, useNativePad, watchNativePads } from "../composables/useNativePad";
import { withLayout } from "../composables/padLayout";
import { usePadLayout } from "../composables/usePadLayout";
import { useRelay } from "../composables/useRelay";

/**
 * (v0.5.3) Remote Play: o jogo do PC em tela cheia no celular, com baixa latência.
 *
 * - Vídeo H.264/HEVC decodificado por hardware e áudio Opus, pelo receptor WebRTC
 *   (useStreamReceiver), compatível com o transmissor do Desktop.
 * - Paisagem automática e tela cheia, respeitando notch e áreas seguras.
 * - Sem manete física: controle virtual Xbox por cima do vídeo, com opacidade ajustável.
 * - Com manete Bluetooth/USB: só a imagem e um indicador discreto de latência, FPS e rede.
 * - Menu rápido (botão na borda direita ou deslizar da borda): opacidade, perfil, som, encerrar.
 *
 * Toda a entrada vai pelo canal "input" da transmissão (sem retransmissão, menor atraso), que no
 * PC tem prioridade sobre a sessão da sala para o mesmo jogador (P1-P4 não muda).
 */
const props = defineProps<{ incoming: StreamIncoming; slot: number | null }>();
const emit = defineEmits<{ left: [] }>();

const POLL_MS = 8;
/** Reenvia o estado mesmo sem mudança: o canal "input" não retransmite pacotes perdidos. */
const HEARTBEAT_MS = 100;
/** Reenvia o perfil de vez em quando, pelo mesmo motivo. */
const PROFILE_RESEND_MS = 3000;

const video = ref<HTMLVideoElement | null>(null);
const touch = ref<InstanceType<typeof TouchController> | null>(null);
const menuOpen = ref(false);
const { opacity, profile: profileId, audio } = useRemotePlaySettings();
const profile = computed(() => profileById(profileId.value));
const native = useNativePad();
/** (v0.5.4) XInput (Xbox) ou D-Input (PlayStation): o mesmo da tela de controle. */
const { layout } = usePadLayout();
/** (v0.5.4) Celulares pareados neste aparelho (página do controle) jogam junto, pelas manetes 4 a 7. */
const relay = useRelay();
const relayed = ref(0);

const rx = useStreamReceiver({
  incoming: () => props.incoming,
  video,
  jitterMs: () => profile.value.jitterMs,
  audio: () => audio.value,
  onInputOpen: () => {
    sendProfile();
    push(true);
  },
  beforeClose: () => releaseInputs(true),
  onClosed: () => emit("left"),
});

// ------------------------------------------------------------ entrada
const fallbackName = ref<string | null>(null);
let touchState: PadLogical = neutralLogical();
let nativePkt: Uint8Array | null = null;
let lastSent: Uint8Array | null = null;
let lastAt = 0;
let seq = 0;

/**
 * Gamepad API da WebView: sem o plugin nativo, com a ponte quebrada, ou sem a sessão de controle
 * ligada (nesse caso o código nativo não lê a manete e as teclas chegam à WebView).
 */
const gamepadApi = computed(() => native.useFallback.value || native.snapshot.value?.capturing !== true);
const physical = computed(() => native.nativeActive.value || fallbackName.value !== null);

function firstGamepad(): Gamepad | null {
  const pads = Array.from(navigator.getGamepads?.() ?? []).filter((g): g is Gamepad => Boolean(g?.connected));
  return pads.find((g) => g.mapping === "standard") ?? pads[0] ?? null;
}

/** Estado atual de quem comanda: manete nativa, manete pela Gamepad API ou toque. */
function current(): Uint8Array {
  return withLayout(currentRaw(), layout.value);
}

function currentRaw(): Uint8Array {
  if (native.nativeActive.value) return nativePkt ?? buildPacket(null, 0, true);
  if (fallbackName.value !== null) return buildPacket(firstGamepad(), 0, true);
  return encodeTouch(touchState, 0);
}

/** (v0.5.4) Celulares repassados: o que mudou e o reenvio periódico de cada um. */
function pushRelay(): void {
  for (const r of relay.buffer.due(performance.now())) rx.sendPacketAt(r.index, r.packet);
  relayed.value = relay.buffer.size;
}

/** Envia se mudou, ou a cada `HEARTBEAT_MS` mesmo sem mudança. */
function push(force = false): void {
  const packet = withSeq(current(), seq);
  const now = performance.now();
  if (!force && samePacket(lastSent, packet) && now - lastAt < HEARTBEAT_MS) return;
  if (!rx.sendPacket(packet)) return;
  seq = (seq + 1) & 0xffff;
  lastSent = packet;
  lastAt = now;
}

/**
 * Solta tudo no PC (sai do Remote Play, app em segundo plano, menu aberto). `closing`: a conexão
 * vai fechar, então o repasse dos celulares também desliga (eles voltam a este aparelho).
 */
function releaseInputs(closing = false): void {
  touch.value?.release();
  touchState = neutralLogical();
  const neutral = withLayout(physical.value ? buildPacket(null, 0, true) : encodeTouch(neutralLogical(), 0), layout.value);
  if (rx.sendPacket(withSeq(neutral, seq))) seq = (seq + 1) & 0xffff;
  lastSent = null;
  if (closing) {
    for (const r of relay.stop()) rx.sendPacketAt(r.index, r.packet);
    relayed.value = 0;
  }
}

function onTouch(state: PadLogical): void {
  touchState = state;
  if (!physical.value) push();
}

function poll(): void {
  if (gamepadApi.value) {
    const gp = firstGamepad();
    fallbackName.value = gp ? gp.id || "Manete" : null;
  } else {
    fallbackName.value = null;
  }
  push();
  pushRelay();
}

// Trocou o layout no menu: o PC recebe o modo novo no próximo pacote.
watch(layout, () => push(true));

watch(physical, (isPhysical) => {
  // A manete assumiu: solta qualquer dedo que estivesse na tela. Saiu: os botões voltam na hora.
  if (isPhysical) {
    touch.value?.release();
    touchState = neutralLogical();
  }
  push(true);
});

// ------------------------------------------------------------ perfil e som
function sendProfile(): void {
  rx.sendText(bitrateRequest(profile.value));
  // (v0.5.4) Resolução que esta tela aproveita: acima disso o PC reduz a imagem pela metade,
  // o que alivia o decodificador do celular (FPS) e a rede.
  // (v0.5.8) O perfil 🐢 Aparelho leve baixa ainda mais (até 1280 px).
  rx.sendText(maxWidthRequest(profileMaxWidth(viewerMaxWidth(screen.width, screen.height, window.devicePixelRatio), profile.value)));
}

watch(profile, () => {
  rx.applyJitter();
  sendProfile();
});
watch(audio, (on) => rx.setAudio(on));

// ------------------------------------------------------------ menu rápido e gesto da borda
let edge: { id: number; x: number; y: number } | null = null;

function openMenu(): void {
  releaseInputs();
  menuOpen.value = true;
}

function onPointerDown(e: PointerEvent): void {
  edge = e.clientX >= window.innerWidth - 24 ? { id: e.pointerId, x: e.clientX, y: e.clientY } : null;
}

function onPointerMove(e: PointerEvent): void {
  if (!edge || edge.id !== e.pointerId || menuOpen.value) return;
  if (isEdgeSwipe(edge.x, edge.y, e.clientX, e.clientY, window.innerWidth)) {
    edge = null;
    openMenu();
  }
}

function onPointerEnd(e: PointerEvent): void {
  if (edge?.id === e.pointerId) edge = null;
}

async function endStream(): Promise<void> {
  menuOpen.value = false;
  await rx.leave();
}

// ------------------------------------------------------------ indicador
const routeText = computed(() => {
  const r = rx.metrics.value?.route ?? null;
  if (r) return routeLabel(r);
  return props.incoming.route === "lan" ? "LAN" : "Internet";
});
const pingMs = computed(() => rx.metrics.value?.latencyMs ?? null);
const fps = computed(() => rx.metrics.value?.fps ?? null);
const level = computed(() => latencyLevel(pingMs.value));

function fmt(v: number | null, unit: string): string {
  return v === null ? `— ${unit}` : `${Math.round(v)} ${unit}`;
}

// ------------------------------------------------------------ ciclo de vida
let pollTimer: ReturnType<typeof setInterval> | undefined;
let profileTimer: ReturnType<typeof setInterval> | undefined;
let stopForward: (() => void) | undefined;
let wakeLock: { release: () => Promise<void> } | null = null;
let disposed = false;

async function keepAwake(): Promise<void> {
  // A sessão de controle (Android) e o modo imersivo já mantêm a tela ligada; isto cobre o resto.
  const wl = (navigator as Navigator & { wakeLock?: { request: (t: "screen") => Promise<{ release: () => Promise<void> }> } })
    .wakeLock;
  if (!wl || document.hidden) return;
  try {
    wakeLock = await wl.request("screen");
  } catch {
    wakeLock = null;
  }
}

function onVisibility(): void {
  if (document.hidden) releaseInputs();
  else void keepAwake();
}

onMounted(async () => {
  void watchNativePads();
  void setLandscape(true);
  void setImmersive(true);
  void keepAwake();
  pollTimer = setInterval(poll, POLL_MS);
  profileTimer = setInterval(sendProfile, PROFILE_RESEND_MS);
  document.addEventListener("visibilitychange", onVisibility);
  void relay.start();
  const off = await forwardNativePad((p) => {
    nativePkt = p.connected ? nativePacket(p.packet) : null;
    push();
  });
  if (disposed) off();
  else stopForward = off;
});

onUnmounted(() => {
  disposed = true;
  relay.stop();
  clearInterval(pollTimer);
  clearInterval(profileTimer);
  document.removeEventListener("visibilitychange", onVisibility);
  stopForward?.();
  void wakeLock?.release().catch(() => {});
  void setImmersive(false);
  void setLandscape(false);
});
</script>

<template>
  <div
    class="rp"
    :data-input="physical ? 'physical' : 'touch'"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerEnd"
    @pointercancel="onPointerEnd"
  >
    <video ref="video" class="rp__video" autoplay playsinline disablepictureinpicture></video>

    <!-- Sem manete: controle virtual por cima do jogo, com a opacidade escolhida. -->
    <div v-if="!physical" class="rp__touch" :style="{ opacity }">
      <TouchController ref="touch" :layout="layout" @change="onTouch" />
    </div>

    <!-- Indicador discreto: latência, FPS e rede. -->
    <div class="rp__hud" :class="`rp__hud--${level}`" role="status" aria-live="off">
      <span class="rp__dot" aria-hidden="true"></span>
      <span>{{ fmt(pingMs, "ms") }}</span>
      <span>{{ fmt(fps, "FPS") }}</span>
      <span>{{ routeText }}</span>
      <span v-if="slot" class="rp__slot">P{{ slot }}</span>
    </div>

    <button class="rp__handle" type="button" aria-label="Abrir o menu rápido da sessão" @click="openMenu">
      <span aria-hidden="true">⋮</span>
    </button>

    <div v-if="rx.phase.value !== 'playing' || rx.message.value" class="rp__status" role="status">
      <p v-if="rx.phase.value === 'connecting'">Conectando ao jogo de {{ incoming.peer }}…</p>
      <p v-if="rx.message.value">{{ rx.message.value }}</p>
      <div v-if="rx.phase.value === 'failed'" class="rp__actions">
        <button class="btn" type="button" @click="rx.reconnect">↻ Reconectar</button>
        <button class="btn btn--ghost" type="button" @click="rx.leave">Fechar</button>
      </div>
    </div>

    <button v-if="rx.soundBlocked.value" class="btn rp__unmute" type="button" @click="rx.play">🔊 Tocar para ativar o som</button>

    <p v-if="!physical" class="rp__rotate" role="status">⟳ Gire o aparelho para jogar deitado.</p>

    <RemotePlayMenu
      v-if="menuOpen"
      v-model:opacity="opacity"
      v-model:profile="profileId"
      v-model:audio="audio"
      v-model:layout="layout"
      :peer="incoming.peer"
      :physical="physical"
      :metrics="rx.metrics.value"
      :relayed="relayed"
      @close="menuOpen = false"
      @end="endStream"
    />
  </div>
</template>

<style scoped>
/* Acima da tela de controle (z-index 80) e do aviso de transmissão. */
.rp {
  position: fixed;
  inset: 0;
  z-index: 100;
  overflow: hidden;
  color: var(--text);
  background: #000;
  touch-action: none;
  overscroll-behavior: none;
  -webkit-user-select: none;
  user-select: none;
}

/* "contain": a imagem inteira aparece; o notch só cobre as faixas pretas laterais. */
.rp__video {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: #000;
  pointer-events: none;
}

.rp__touch {
  position: absolute;
  inset: 0;
  z-index: 1;
  transition: opacity 120ms ease;
  /*
   * (v0.5.4) Camada própria e isolada: apertar um botão redesenha só os botões, e o vídeo por
   * baixo (camada do decodificador) não precisa ser recomposto junto com eles.
   */
  contain: layout paint style;
  will-change: opacity;
}

/* O controle virtual fica por cima do vídeo: sem o fundo da tela de controle. */
.rp__touch :deep(.touch-pad) {
  background: transparent;
}

.rp__hud {
  position: absolute;
  top: max(6px, env(safe-area-inset-top));
  left: 50%;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px 10px;
  font-family: var(--font-mono);
  font-size: 11px;
  white-space: nowrap;
  color: rgb(255 255 255 / 0.85);
  background: rgb(0 0 0 / 0.45);
  border-radius: 999px;
  transform: translateX(-50%);
  pointer-events: none;
}

/* Com a manete física, o indicador vai para o canto: só ele fica sobre a imagem. */
.rp[data-input="physical"] .rp__hud {
  left: max(8px, env(safe-area-inset-left));
  transform: none;
  opacity: 0.75;
}

.rp__dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #8a8e9c;
}
.rp__hud--good .rp__dot {
  background: #3ddc84;
}
.rp__hud--fair .rp__dot {
  background: #facc15;
}
.rp__hud--poor .rp__dot {
  background: #ef233c;
}

.rp__slot {
  font-weight: 700;
  color: var(--accent-bright);
}

/* Botão discreto na borda direita (área de toque de 44px, desenho pequeno). */
.rp__handle {
  position: absolute;
  top: 50%;
  right: env(safe-area-inset-right);
  z-index: 3;
  display: grid;
  place-items: center;
  width: 22px;
  min-height: 64px;
  padding: 0;
  font-size: 18px;
  line-height: 1;
  color: var(--text);
  background: var(--surface-raised);
  border: 1px solid var(--border-strong);
  border-right: 0;
  border-radius: 10px 0 0 10px;
  opacity: 0.4;
  transform: translateY(-50%);
  cursor: pointer;
}

.rp__handle:active,
.rp__handle:focus-visible {
  opacity: 0.9;
}

.rp__status {
  position: absolute;
  inset: 0;
  z-index: 4;
  display: grid;
  place-content: center;
  gap: var(--space-3);
  padding: 24px;
  text-align: center;
  color: #fff;
  pointer-events: none;
}

.rp__actions {
  display: flex;
  gap: var(--space-3);
  justify-content: center;
  pointer-events: auto;
}

.rp__unmute {
  position: absolute;
  bottom: max(16px, env(safe-area-inset-bottom));
  left: 50%;
  z-index: 5;
  transform: translateX(-50%);
}

/* Em retrato (iPhone, que não trava a orientação) os botões não cabem sobre o vídeo. */
.rp__rotate {
  display: none;
  position: absolute;
  right: 0;
  bottom: max(12px, env(safe-area-inset-bottom));
  left: 0;
  z-index: 4;
  font-weight: 600;
  text-align: center;
  color: #fff;
  pointer-events: none;
}

@media (orientation: portrait) {
  .rp__rotate {
    display: block;
  }
}

@media (prefers-reduced-motion: reduce) {
  .rp__touch {
    transition: none;
  }
}
</style>
