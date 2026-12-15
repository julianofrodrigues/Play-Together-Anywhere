<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { FriendStatus } from "../types";
import ConnectionBadge from "../components/ConnectionBadge.vue";
import ThemeToggle from "../components/ThemeToggle.vue";
import TouchController from "../components/mobile/TouchController.vue";
import PhysicalPadStatus from "../components/mobile/PhysicalPadStatus.vue";
import OledLock from "../components/mobile/OledLock.vue";
import { buildPacket, samePacket } from "../composables/friendPacket";
import { encodeTouch, type PadLogical } from "../composables/touchPad";
import { mobileControllerActive } from "../composables/useFriend";
import { useHaptics } from "../composables/useHaptics";
import {
  ensureUnlocked,
  setLandscape,
  setShowOverLockScreen,
  useNativePad,
  watchNativePads,
} from "../composables/useNativePad";
import { sessionText } from "../composables/useControllerSession";
import { layoutChip, withLayout } from "../composables/padLayout";
import { usePadLayout } from "../composables/usePadLayout";

/**
 * (v0.5.2) Tela de controle do celular, aberta quando o celular entra na sala de um amigo.
 *
 * - Sem manete física: controle virtual Xbox completo (multitoque e resposta tátil).
 * - Com manete física (Bluetooth ou USB-C/OTG): o controle virtual some suavemente e aparece o
 *   cartão da manete (nome, bateria, slot). A entrada vem 100% da manete: pelo código nativo
 *   (prioridade no Rust) ou, sem ele, pela Gamepad API.
 * - A manete desconectou: os botões da tela voltam na hora, na mesma sessão e no mesmo slot.
 * - 🔒 Tela bloqueada: Modo Economia OLED (tela preta, brilho mínimo, toques bloqueados).
 */
/**
 * (v0.5.6) `direct`: modo controle direto pelo QR Code do PC (`DirectController.vue`). Muda só para
 * onde vão os pacotes (`pad_link_input` em vez de `friend_input`) e os textos; o resto é igual.
 */
const props = withDefaults(defineProps<{ status: FriendStatus; direct?: boolean }>(), { direct: false });
const emit = defineEmits<{ close: []; leave: [] }>();

const native = useNativePad();
const { enabled: haptics } = useHaptics();
/** (v0.5.4) XInput (Xbox) ou D-Input (PlayStation), como na página do controle. */
const { layout, toggle: toggleLayout } = usePadLayout();
const touch = ref<InstanceType<typeof TouchController> | null>(null);
const oled = ref(false);

// ------------------------------------------------------------ fallback: Gamepad API
const POLL_MS = 16;
const fallbackName = ref<string | null>(null);
let poll: ReturnType<typeof setInterval> | undefined;
let seq = 0;
let lastPacket: Uint8Array | null = null;

function send(raw: Uint8Array): void {
  // (v0.5.4) O modo vai em todo pacote: o PC troca o controle virtual (Xbox 360 / DualShock 4).
  const packet = withLayout(raw, layout.value);
  if (samePacket(lastPacket, packet)) return;
  lastPacket = packet;
  void invoke(props.direct ? "pad_link_input" : "friend_input", { packet: Array.from(packet) }).catch(() => {});
}

function firstGamepad(): Gamepad | null {
  const pads = Array.from(navigator.getGamepads?.() ?? []).filter((g): g is Gamepad => Boolean(g?.connected));
  return pads.find((g) => g.mapping === "standard") ?? pads[0] ?? null;
}

function pollGamepadApi(): void {
  if (!native.useFallback.value) {
    fallbackName.value = null;
    return;
  }
  const gp = firstGamepad();
  fallbackName.value = gp ? gp.id || "Manete" : null;
  if (gp) send(buildPacket(gp, seq++));
}

// ------------------------------------------------------------ estado da tela
const physical = computed(() => native.nativeActive.value || fallbackName.value !== null);
const padName = computed(() => native.primary.value?.name ?? fallbackName.value ?? "Manete");
const statusLine = computed(
  () =>
    (props.direct ? `${props.status.slot ? `P${props.status.slot}` : "Controle"} no ${props.status.host ?? "PC"}` : sessionText(props.status)) +
    (physical.value ? ` · ${padName.value}` : ""),
);
/** Android sem o Foreground Service, ou iOS: com a tela bloqueada o controle pode parar. */
const lockHint = computed(() => native.available.value && native.background.value === false);

function onTouch(state: PadLogical): void {
  if (physical.value) return;
  send(encodeTouch(state, seq++));
}

watch(physical, (isPhysical) => {
  // A manete assumiu: solta qualquer dedo que estivesse na tela.
  if (isPhysical) touch.value?.release();
  else lastPacket = null;
});

// Trocou o layout: manda o estado atual de novo já com o modo novo.
watch(layout, () => {
  if (lastPacket) send(lastPacket);
});

/**
 * A tela de controle pode aparecer por cima da tela de bloqueio. Para sair dela (ou da sala) é
 * preciso desbloquear o aparelho: quem pegar o celular bloqueado não chega ao resto do app.
 */
async function guarded(action: "close" | "leave"): Promise<void> {
  if (!(await ensureUnlocked())) return;
  if (action === "close") emit("close");
  else emit("leave");
}

function onVisibility(): void {
  // App em segundo plano: nada fica apertado no PC do amigo.
  if (document.hidden) touch.value?.release();
}

onMounted(() => {
  mobileControllerActive.value = true;
  void watchNativePads();
  void setLandscape(true);
  void setShowOverLockScreen(true);
  poll = setInterval(pollGamepadApi, POLL_MS);
  document.addEventListener("visibilitychange", onVisibility);
});

onUnmounted(() => {
  mobileControllerActive.value = false;
  clearInterval(poll);
  document.removeEventListener("visibilitychange", onVisibility);
  void setLandscape(false);
  void setShowOverLockScreen(false);
});
</script>

<template>
  <div class="pad-view" :data-input="physical ? 'physical' : 'touch'" :data-layout="layout">
    <header class="pad-bar">
      <span class="pad-bar__slot" :class="{ 'pad-bar__slot--off': !status.slot }">
        {{ status.slot ? `P${status.slot}` : "P?" }}
      </span>
      <ConnectionBadge :link="status.route" />
      <span class="pad-bar__mode">{{ physical ? "Manete física" : "Toque" }}</span>
      <span class="pad-bar__spacer"></span>
      <button
        v-if="!physical"
        class="chip"
        type="button"
        :aria-pressed="haptics"
        @click="haptics = !haptics"
      >
        {{ haptics ? "📳 Vibração" : "📴 Vibração" }}
      </button>
      <button
        class="chip"
        type="button"
        aria-label="Trocar tipo de controle"
        :aria-pressed="layout === 'dinput'"
        @click="toggleLayout"
      >
        {{ layoutChip(layout) }}
      </button>
      <ThemeToggle class="chip" />
      <button class="chip" type="button" @click="oled = true">🔒 Tela bloqueada</button>
      <button class="chip" type="button" @click="guarded('close')">✕ Fechar</button>
      <button class="chip chip--danger" type="button" @click="guarded('leave')">{{ direct ? "Desconectar" : "Sair da sala" }}</button>
    </header>

    <!-- Some suavemente quando a manete conecta; volta na hora quando ela desconecta. -->
    <Transition name="pad-swap" :duration="{ enter: 0, leave: 220 }">
      <TouchController v-if="!physical" ref="touch" :layout="layout" @change="onTouch" />
    </Transition>

    <Transition name="pad-card">
      <div v-if="physical" class="pad-view__physical">
        <PhysicalPadStatus
          :name="padName"
          :slot="status.slot"
          :connection="native.primary.value?.connection ?? null"
          :battery="native.primary.value?.battery ?? null"
          :fallback="!native.nativeActive.value"
        />
        <p v-if="lockHint" class="pad-view__hint">
          Para jogar com a tela "bloqueada", use 🔒 Tela bloqueada: a tela fica preta e a manete continua funcionando.
        </p>
      </div>
    </Transition>

    <p v-if="!physical" class="pad-view__rotate" role="status">⟳ Gire o aparelho para jogar deitado.</p>

    <OledLock v-if="oled" :status="statusLine" @exit="oled = false" />
  </div>
</template>

<style scoped>
.pad-view {
  position: fixed;
  inset: 0;
  z-index: 80;
  overflow: hidden;
  padding: env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left);
  color: var(--text);
  background: var(--bg-decoration), var(--bg);
  touch-action: none;
  overscroll-behavior: none;
}

/*
 * (v0.5.5) Tema Claro + D-Input: a tela inteira do controle (barra, P1-P4, botões da barra e o
 * controle de toque) usa o azul do layout PlayStation, como a página do controle faz com
 * `:root[data-theme="light-xbox360"][data-layout="playstation"]` (controller.css). Fica só nesta
 * tela: o painel do app continua com as cores do tema.
 */
html[data-theme="light-xbox360"] .pad-view[data-layout="dinput"] {
  --accent: #0b5cc4;
  --accent-bright: #2b7de9;
  --border-strong: #0b5cc4;
  --focus-ring: #2b7de9;
}

.pad-bar {
  position: absolute;
  top: max(6px, env(safe-area-inset-top));
  left: 50%;
  z-index: 3;
  display: flex;
  align-items: center;
  gap: 6px;
  max-width: calc(100vw - 2 * 34vmin);
  overflow-x: auto;
  transform: translateX(-50%);
  font-size: 0.8rem;
  white-space: nowrap;
}

/* Com a manete física, a barra pode usar a largura toda (não há gatilhos virtuais nos cantos). */
.pad-view[data-input="physical"] .pad-bar {
  max-width: calc(100vw - 24px);
}

.pad-bar__slot {
  padding: 2px 10px;
  font-weight: 700;
  color: var(--on-accent);
  background: var(--accent);
  border-radius: var(--radius);
}

.pad-bar__slot--off {
  color: var(--text-muted);
  background: var(--surface-raised);
}

.pad-bar__mode {
  color: var(--text-muted);
}

.pad-bar__spacer {
  width: 2px;
}

.chip,
.pad-bar :deep(.btn) {
  min-height: 32px;
  padding: 4px 8px;
  font: inherit;
  font-size: 0.72rem;
  font-weight: 500;
  color: var(--text-muted);
  background: var(--surface-raised);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  box-shadow: none;
  clip-path: none;
  cursor: pointer;
}

.chip[aria-pressed="true"] {
  color: var(--text);
  border-color: var(--border-strong);
}

.chip--danger {
  color: var(--danger);
}

.pad-view__physical {
  position: absolute;
  inset: 0;
  display: grid;
  place-content: center;
  justify-items: center;
  gap: var(--space-3);
  padding: 56px 16px 16px;
  overflow-y: auto;
}

.pad-view__hint {
  max-width: 520px;
  font-size: var(--text-sm);
  text-align: center;
  color: var(--text-muted);
}

/* Em retrato o controle virtual não cabe: pede para girar (o Android já trava em paisagem). */
.pad-view__rotate {
  display: none;
  position: absolute;
  inset: 0;
  z-index: 2;
  place-content: center;
  padding: 24px;
  font-weight: 600;
  text-align: center;
  background: var(--bg-decoration), var(--bg);
}

@media (orientation: portrait) {
  .pad-view__rotate {
    display: grid;
  }
}

.pad-swap-leave-active {
  transition:
    opacity 220ms ease,
    transform 220ms ease;
}
.pad-swap-leave-to {
  opacity: 0;
  transform: scale(0.97);
}

.pad-card-enter-active {
  transition:
    opacity 220ms ease 120ms,
    transform 220ms ease 120ms;
}
.pad-card-enter-from {
  opacity: 0;
  transform: translateY(8px);
}

@media (prefers-reduced-motion: reduce) {
  .pad-swap-leave-active,
  .pad-card-enter-active {
    transition: none;
  }
}
</style>
