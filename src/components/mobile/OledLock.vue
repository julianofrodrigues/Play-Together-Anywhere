<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { setOled } from "../../composables/useNativePad";

/**
 * (v0.5.2) Modo Tela Bloqueada / Economia OLED.
 *
 * Tela preta pura (#000: num painel OLED os pixels ficam apagados) com brilho mínimo e a tela
 * sempre ligada, para a manete física, o Bluetooth e a conexão com o PC continuarem funcionando.
 * Todos os toques são bloqueados; para sair, toque e segure por 3 segundos.
 * O texto discreto muda de lugar a cada minuto para não marcar a tela.
 */
defineProps<{ status: string }>();
const emit = defineEmits<{ exit: [] }>();

const HOLD_MS = 3000;
const progress = ref(0);
const spot = ref({ top: 50, left: 50 });
let holdStart = 0;
let raf = 0;
let mover: ReturnType<typeof setInterval> | undefined;

function frame(now: number): void {
  progress.value = Math.min(1, (now - holdStart) / HOLD_MS);
  if (progress.value >= 1) {
    cancelHold();
    emit("exit");
    return;
  }
  raf = requestAnimationFrame(frame);
}

function startHold(e: PointerEvent): void {
  e.preventDefault();
  if (raf) return;
  holdStart = performance.now();
  raf = requestAnimationFrame(frame);
}

function cancelHold(): void {
  cancelAnimationFrame(raf);
  raf = 0;
  progress.value = 0;
}

onMounted(() => {
  void setOled(true);
  mover = setInterval(() => {
    spot.value = { top: 20 + Math.random() * 60, left: 20 + Math.random() * 60 };
  }, 60_000);
});

onUnmounted(() => {
  cancelHold();
  clearInterval(mover);
  void setOled(false);
});
</script>

<template>
  <div
    class="oled"
    role="dialog"
    aria-modal="true"
    aria-label="Modo Tela Bloqueada. Toque e segure por 3 segundos para sair."
    @pointerdown="startHold"
    @pointerup="cancelHold"
    @pointercancel="cancelHold"
    @pointerleave="cancelHold"
    @contextmenu.prevent
  >
    <div class="oled__info" :style="{ top: `${spot.top}%`, left: `${spot.left}%` }">
      <p>🔒 {{ status }}</p>
      <p>Toque e segure por 3 s para sair</p>
      <div class="oled__bar" :style="{ transform: `scaleX(${progress})` }"></div>
    </div>
  </div>
</template>

<style scoped>
/* Fica sempre preto puro, nos dois temas: é o que economiza bateria num painel OLED. */
.oled {
  position: fixed;
  inset: 0;
  z-index: 1000;
  background: #000;
  touch-action: none;
  -webkit-user-select: none;
  user-select: none;
  cursor: none;
}

.oled__info {
  position: absolute;
  width: max-content;
  max-width: 80vw;
  transform: translate(-50%, -50%);
  text-align: center;
  font-size: 0.75rem;
  line-height: 1.5;
  /* Quase apagado: legível de perto, sem acender o painel. */
  color: #3a3a3a;
  pointer-events: none;
}

.oled__info p {
  margin: 0;
}

.oled__bar {
  height: 2px;
  margin-top: 6px;
  background: #5a5a5a;
  transform-origin: left center;
}
</style>
