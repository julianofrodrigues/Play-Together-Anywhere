<script setup lang="ts">
import { computed, ref } from "vue";
import type { CaptureSource, StreamLink, StreamSources, StreamWindow } from "../types";
import ConnectionBadge from "./ConnectionBadge.vue";
import { canCaptureDevice } from "../composables/useScreenCapture";

const props = defineProps<{
  links: StreamLink[];
  loadSources: () => Promise<StreamSources>;
}>();
const emit = defineEmits<{ start: [source: CaptureSource, linkIds: number[]] }>();

/** Taxas de `SendParams` em src-tauri/src/stream/media.rs, em Mbit/s. */
const LAN_MBPS = 20;
const NET_MBPS = 8;

const dialog = ref<HTMLDialogElement | null>(null);
const sources = ref<StreamSources | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);
const filter = ref("");
/** "monitor" ou o id da janela. Começa vazio: o usuário escolhe de propósito o que vai mostrar. */
const chosen = ref<"monitor" | "device" | number | null>(null);
/** (v0.5.5) No celular a única fonte é a própria tela (captura nativa); no PC, monitor ou janela. */
const isDevice = canCaptureDevice;
const selected = ref<Set<number>>(new Set());

const windows = computed<StreamWindow[]>(() => {
  const q = filter.value.trim().toLowerCase();
  const list = sources.value?.windows ?? [];
  return q ? list.filter((w) => `${w.title} ${w.process}`.toLowerCase().includes(q)) : list;
});
const chosenLabel = computed(() => {
  if (chosen.value === "monitor") return "a tela inteira";
  if (chosen.value === "device") return "a tela e o som deste celular";
  const w = sources.value?.windows.find((x) => x.id === chosen.value);
  return w ? `"${w.title}"` : "";
});
const anyInternet = computed(() => props.links.some((l) => selected.value.has(l.id) && l.route === "internet"));
const uploadMbps = computed(() => selected.value.size * (anyInternet.value ? NET_MBPS : LAN_MBPS));
const canStart = computed(() => chosen.value !== null && selected.value.size > 0);

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

async function refresh(): Promise<void> {
  loading.value = true;
  error.value = null;
  try {
    sources.value = await props.loadSources();
    // A janela escolhida pode ter sido fechada.
    if (typeof chosen.value === "number" && !sources.value.windows.some((w) => w.id === chosen.value)) chosen.value = null;
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}

function open(): void {
  // No celular só existe uma fonte, então ela já vem marcada (o consentimento do sistema vem depois).
  chosen.value = isDevice ? "device" : null;
  filter.value = "";
  // Todos os amigos conectados já vêm marcados.
  selected.value = new Set(props.links.map((l) => l.id));
  dialog.value?.showModal();
  void refresh();
}

function toggle(id: number): void {
  const next = new Set(selected.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  selected.value = next;
}

function submit(): void {
  if (!canStart.value || chosen.value === null) return;
  const source: CaptureSource =
    chosen.value === "monitor" ? { kind: "monitor" } : chosen.value === "device" ? { kind: "device" } : { kind: "window", id: chosen.value };
  emit("start", source, [...selected.value]);
  dialog.value?.close();
}

defineExpose({ open });
</script>

<template>
  <dialog ref="dialog" class="dialog" aria-labelledby="setup-title">
    <form class="panel" @submit.prevent="submit">
      <div class="panel__inner setup">
        <header class="setup__header">
          <h2 id="setup-title">Transmitir</h2>
          <button class="btn btn--ghost" type="button" aria-label="Fechar" @click="dialog?.close()">✕</button>
        </header>

        <section class="step" aria-labelledby="step-source">
          <div class="step__head">
            <h3 id="step-source" class="label">1. O que transmitir</h3>
            <button v-if="!isDevice" class="btn btn--ghost btn--small" type="button" :disabled="loading" @click="refresh">
              {{ loading ? "Atualizando…" : "↻ Atualizar lista" }}
            </button>
          </div>
          <!-- (v0.5.5) Celular: a própria tela e o som interno (Android: MediaProjection; iOS: ReplayKit). -->
          <template v-if="isDevice">
            <p class="hint">
              O sistema vai perguntar se você permite gravar ou transmitir a tela. Tudo o que aparece nela, inclusive
              notificações, vai para os amigos escolhidos. Para jogar, abra o jogo depois de começar.
            </p>
            <ul class="sources" role="radiogroup" aria-labelledby="step-source">
              <li>
                <label class="source" :class="{ 'source--on': chosen === 'device' }">
                  <input v-model="chosen" type="radio" name="source" value="device" />
                  <span class="source__text">
                    <strong>📱 Tela do celular</strong>
                    <span class="hint">A tela inteira e o som interno do aparelho, com codificação de vídeo por hardware.</span>
                  </span>
                </label>
              </li>
            </ul>
          </template>
          <p v-if="!isDevice" class="hint">
            Escolha a janela do jogo. Só ela vai para os amigos, mesmo se outra janela ficar por cima dela.
          </p>
          <input
            v-if="!isDevice && (sources?.windows.length ?? 0) > 6"
            v-model="filter"
            class="input"
            type="search"
            placeholder="Procurar janela…"
            aria-label="Procurar janela"
          />
          <p v-if="error" class="warn" role="alert">{{ error }}</p>
          <p v-if="!isDevice && sources && !sources.canCaptureWindows" class="warn">
            Este Windows não permite capturar uma janela só (precisa do Windows 10 versão 1903 ou mais novo). Dá para
            transmitir a tela inteira.
          </p>
          <ul v-if="!isDevice" class="sources" role="radiogroup" aria-labelledby="step-source">
            <li v-for="w in windows" :key="w.id">
              <label class="source" :class="{ 'source--on': chosen === w.id }">
                <input v-model="chosen" type="radio" name="source" :value="w.id" />
                <span class="source__text">
                  <strong class="source__title">{{ w.title }}</strong>
                  <span class="hint">
                    {{ w.process || "aplicativo" }}
                    <template v-if="w.minimized"> · minimizada (restaure antes de transmitir)</template>
                    <template v-else> · {{ w.width }}×{{ w.height }}</template>
                  </span>
                </span>
              </label>
            </li>
            <li v-if="sources && sources.canCaptureWindows && !windows.length" class="hint">
              Nenhuma janela encontrada. Abra o jogo e clique em <strong>Atualizar lista</strong>.
            </li>
            <li>
              <label class="source source--monitor" :class="{ 'source--on': chosen === 'monitor' }">
                <input v-model="chosen" type="radio" name="source" value="monitor" />
                <span class="source__text">
                  <strong>🖥️ Tela inteira</strong>
                  <span class="hint">Tudo o que aparece no monitor principal, inclusive notificações e outras janelas.</span>
                </span>
              </label>
            </li>
          </ul>
        </section>

        <section class="step" aria-labelledby="step-friends">
          <h3 id="step-friends" class="label">2. Para quem</h3>
          <ul class="friends">
            <li v-for="l in links" :key="l.id">
              <label class="friend">
                <input type="checkbox" :checked="selected.has(l.id)" @change="toggle(l.id)" />
                <strong>{{ l.peer }}</strong>
                <ConnectionBadge :link="l.route" />
              </label>
            </li>
          </ul>
          <p class="hint">
            Cada amigo recebe a própria cópia. Upload estimado: <strong>~{{ uploadMbps }} Mbit/s</strong>
            <template v-if="anyInternet"> (com alguém pela Internet, todos recebem a qualidade da Internet)</template>.
          </p>
        </section>

        <footer class="setup__footer">
          <p class="hint">
            <template v-if="canStart">Vai transmitir {{ chosenLabel }}{{ isDevice ? "" : " e o som do PC" }} para {{ selected.size }} {{ selected.size === 1 ? "amigo" : "amigos" }}.</template>
            <template v-else>Escolha o que transmitir e pelo menos um amigo.</template>
          </p>
          <button class="btn" type="submit" :disabled="!canStart">📺 Transmitir</button>
        </footer>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.dialog {
  width: min(640px, calc(100vw - 32px));
  max-height: calc(100vh - 32px);
  padding: 0;
  color: var(--text);
  background: transparent;
  border: 0;
}

.dialog::backdrop {
  background: rgb(0 0 0 / 0.6);
}

.setup {
  display: grid;
  gap: var(--space-4);
}

.setup__header,
.step__head,
.setup__footer {
  display: flex;
  gap: var(--space-3);
  align-items: center;
  justify-content: space-between;
}

.setup__header h2 {
  font-size: var(--text-lg);
}

.step {
  display: grid;
  gap: var(--space-2);
}

.sources,
.friends {
  display: grid;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  list-style: none;
}

.sources {
  max-height: 280px;
  overflow-y: auto;
}

.source {
  display: flex;
  gap: var(--space-3);
  align-items: flex-start;
  padding: var(--space-2) var(--space-3);
  cursor: pointer;
  box-shadow: inset 0 0 0 1px var(--border-strong);
}

.source--on {
  box-shadow: inset 0 0 0 2px var(--accent-bright);
}

.source__text {
  display: grid;
  min-width: 0;
}

.source__title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.friend {
  display: flex;
  gap: var(--space-3);
  align-items: center;
  cursor: pointer;
}

.hint {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.warn {
  font-size: var(--text-sm);
  color: var(--danger);
}

.btn--small {
  padding: var(--space-1) var(--space-3);
  font-size: var(--text-sm);
}
</style>
