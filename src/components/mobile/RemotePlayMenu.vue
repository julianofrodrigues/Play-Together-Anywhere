<script setup lang="ts">
import { computed, onMounted, onUnmounted } from "vue";
import ThemeToggle from "../ThemeToggle.vue";
import { OPACITY_MAX, OPACITY_MIN, PROFILES, type ProfileId } from "../../composables/remotePlay";
import { bottleneck, bottleneckText, type StreamMetrics } from "../../composables/streamMetrics";
import { layoutChip, type PadLayout } from "../../composables/padLayout";

/**
 * (v0.5.3) Menu rápido do Remote Play. Abre pelo botão discreto na borda direita ou deslizando o
 * dedo da borda direita para dentro. Ajusta a opacidade dos botões, o perfil de bitrate/latência
 * e o som, e encerra a stream. As cores seguem o Modo Escuro e o Modo Claro.
 * (v0.5.4) Também troca entre XInput (Xbox) e D-Input (PlayStation).
 */
const opacity = defineModel<number>("opacity", { required: true });
const profile = defineModel<ProfileId>("profile", { required: true });
const audio = defineModel<boolean>("audio", { required: true });
/** (v0.5.4) XInput (Xbox) ou D-Input (PlayStation). */
const layout = defineModel<PadLayout>("layout", { required: true });

const props = defineProps<{
  peer: string;
  /** Manete física conectada: os botões virtuais estão escondidos. */
  physical: boolean;
  metrics: StreamMetrics | null;
  /** (v0.5.4) Celulares deste aparelho repassados para a transmissão agora. */
  relayed?: number;
}>();
const emit = defineEmits<{ close: []; end: [] }>();

const percent = computed(() => `${Math.round(opacity.value * 100)}%`);
const decoderText = computed(() => {
  const m = props.metrics;
  if (!m?.codec) return "Aguardando a imagem…";
  const hw = m.hardwareDecoder === true ? "hardware" : m.hardwareDecoder === false ? "software" : "decodificador";
  const size = m.width && m.height ? ` · ${m.width}×${m.height}` : "";
  return `${m.codec} · ${hw}${m.decoder ? ` (${m.decoder})` : ""}${size}`;
});

function num(v: number | null | undefined, unit: string): string {
  return typeof v === "number" ? `${v} ${unit}` : `— ${unit}`;
}

function onOpacity(e: Event): void {
  opacity.value = Number((e.target as HTMLInputElement).value);
}

function onKey(e: KeyboardEvent): void {
  if (e.key === "Escape") emit("close");
}

onMounted(() => window.addEventListener("keydown", onKey));
onUnmounted(() => window.removeEventListener("keydown", onKey));
</script>

<template>
  <div class="rp-menu" @pointerdown.self="emit('close')">
    <aside class="panel rp-menu__sheet" role="dialog" aria-modal="true" aria-labelledby="rp-menu-title">
      <div class="panel__inner rp-menu__inner">
        <header class="rp-menu__head">
          <h2 id="rp-menu-title" class="label">Menu rápido · {{ peer }}</h2>
          <button class="btn btn--ghost rp-menu__close" type="button" aria-label="Fechar o menu" @click="emit('close')">✕</button>
        </header>

        <section class="rp-menu__group" aria-labelledby="rp-opacity">
          <label id="rp-opacity" class="label" for="rp-opacity-range">Opacidade dos botões: {{ percent }}</label>
          <input
            id="rp-opacity-range"
            class="rp-menu__range"
            type="range"
            :min="OPACITY_MIN"
            :max="OPACITY_MAX"
            step="0.05"
            :value="opacity"
            @input="onOpacity"
          />
          <p v-if="physical" class="rp-menu__hint">Manete física conectada: os botões da tela estão escondidos.</p>
        </section>

        <fieldset class="rp-menu__group">
          <legend class="label">Perfil de bitrate / latência</legend>
          <label v-for="p in PROFILES" :key="p.id" class="rp-menu__option" :class="{ 'is-on': profile === p.id }">
            <input v-model="profile" type="radio" name="rp-profile" :value="p.id" />
            <span>
              <strong>{{ p.label }}</strong>
              <small>{{ p.hint }}</small>
            </span>
          </label>
          <p class="rp-menu__hint">O limite de taxa vale para todos que assistem a esta transmissão.</p>
        </fieldset>

        <section class="rp-menu__group rp-menu__row">
          <button class="btn btn--ghost" type="button" :aria-pressed="audio" @click="audio = !audio">
            {{ audio ? "🔊 Som ligado" : "🔇 Som desligado" }}
          </button>
          <ThemeToggle />
          <!-- (v0.5.4) Mesmo botão da tela de controle e da página do controle. -->
          <button
            class="btn btn--ghost"
            type="button"
            aria-label="Trocar tipo de controle"
            :aria-pressed="layout === 'dinput'"
            @click="layout = layout === 'dinput' ? 'xinput' : 'dinput'"
          >
            {{ layoutChip(layout) }}
          </button>
        </section>
        <p class="rp-menu__hint">
          XInput: o PC vê um controle de Xbox. D-Input: um DualShock 4 (PlayStation), com △ ○ ✕ □ na tela.
        </p>
        <p v-if="relayed" class="rp-menu__hint">
          📱 {{ relayed }} {{ relayed === 1 ? "celular pareado" : "celulares pareados" }} neste aparelho
          {{ relayed === 1 ? "está jogando" : "estão jogando" }} junto nesta transmissão.
        </p>

        <p class="rp-menu__hint rp-menu__tech" title="Codec e decodificador do vídeo recebido">🎞️ {{ decoderText }}</p>

        <!-- (v0.5.8) Diagnóstico: em que etapa o atraso e a perda de FPS acontecem. -->
        <section class="rp-menu__group" aria-labelledby="rp-diag">
          <h3 id="rp-diag" class="label">Diagnóstico</h3>
          <dl class="rp-menu__diag">
            <div><dt>Chegando</dt><dd>{{ num(metrics?.receivedFps, "FPS") }}</dd></div>
            <div><dt>Decodificados</dt><dd>{{ num(metrics?.decodedFps, "FPS") }}</dd></div>
            <div><dt>Na tela</dt><dd>{{ num(metrics?.fps, "FPS") }}</dd></div>
            <div><dt>Rede (ida e volta)</dt><dd>{{ num(metrics?.rttMs, "ms") }}</dd></div>
            <div><dt>Buffer</dt><dd>{{ num(metrics?.bufferMs, "ms") }}</dd></div>
            <div><dt>Decodificação</dt><dd>{{ num(metrics?.decodeMs, "ms/quadro") }}</dd></div>
            <div><dt>Perdidos (1 s)</dt><dd>{{ metrics ? `${metrics.lostPackets} pacotes · ${metrics.droppedFrames} quadros` : "—" }}</dd></div>
          </dl>
          <p class="rp-menu__hint" role="status">{{ bottleneckText(bottleneck(metrics)) }}</p>
        </section>

        <button class="btn rp-menu__end" type="button" @click="emit('end')">⏹ Encerrar stream</button>
      </div>
    </aside>
  </div>
</template>

<style scoped>
.rp-menu {
  position: absolute;
  inset: 0;
  z-index: 20;
  display: flex;
  justify-content: flex-end;
  background: rgb(0 0 0 / 0.35);
  touch-action: auto;
}

.rp-menu__sheet {
  width: min(380px, 86vw);
  height: 100%;
  overflow-y: auto;
  box-shadow: var(--glow);
}

.rp-menu__inner {
  display: grid;
  align-content: start;
  gap: var(--space-4);
  min-height: 100%;
  padding-top: max(var(--space-4), env(safe-area-inset-top));
  padding-right: max(var(--space-4), env(safe-area-inset-right));
  padding-bottom: max(var(--space-4), env(safe-area-inset-bottom));
}

.rp-menu__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}

.rp-menu__head h2 {
  word-break: break-word;
}

.rp-menu__close {
  min-width: 44px;
}

.rp-menu__group {
  display: grid;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  border: 0;
}

.rp-menu__row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.rp-menu__range {
  width: 100%;
  min-height: 44px;
  accent-color: var(--accent-bright);
}

.rp-menu__option {
  display: flex;
  gap: var(--space-3);
  align-items: flex-start;
  padding: var(--space-2) var(--space-3);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  cursor: pointer;
}

.rp-menu__option.is-on {
  border-color: var(--border-strong);
  box-shadow: var(--glow);
}

.rp-menu__option input {
  margin-top: 4px;
  accent-color: var(--accent-bright);
}

.rp-menu__option span {
  display: grid;
  gap: 2px;
}

.rp-menu__option small,
.rp-menu__hint {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.rp-menu__tech {
  word-break: break-word;
}

/* (v0.5.8) Diagnóstico: duas colunas, números alinhados. */
.rp-menu__diag {
  display: grid;
  gap: 2px;
  margin: 0;
  font-size: 12px;
}

.rp-menu__diag div {
  display: flex;
  justify-content: space-between;
  gap: 12px;
}

.rp-menu__diag dt {
  color: var(--text-muted);
}

.rp-menu__diag dd {
  margin: 0;
  font-family: var(--font-mono);
}

.rp-menu__end {
  justify-self: stretch;
  color: var(--on-accent);
  background: var(--danger);
}
</style>
