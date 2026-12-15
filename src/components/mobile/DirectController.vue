<script setup lang="ts">
import { computed, ref, watch } from "vue";
import ControllerView from "../../views/ControllerView.vue";
import { usePadLink } from "../../composables/usePadLink";
import { asControllerStatus } from "../../composables/padLinkQr";

/**
 * (v0.5.6) Modo controle direto (só no celular): lê o QR Code do botão "Conectar Controle Celular"
 * do PC e vira um controle dele, sem identidade, convite ou sala de amigo. Aparece na tela de
 * boas-vindas e no painel. A tela de controle é a mesma da sala de um amigo (`ControllerView`).
 *
 * `blocked`: outra tela cheia já está aberta (Remote Play ou o controle da sala).
 */
const props = withDefaults(defineProps<{ name?: string; blocked?: boolean }>(), { name: "", blocked: false });

const link = usePadLink();
const open = ref(false);
const pasted = ref("");

const status = computed(() => link.status.value);
const phase = computed(() => status.value?.phase ?? "idle");
const busy = computed(() => link.busy.value || link.scanning.value || phase.value === "connecting");
const controllerStatus = computed(() => (status.value ? asControllerStatus(status.value) : null));

// Entrou: a tela de controle abre sozinha. Saiu (ou o PC desconectou): fecha.
watch(
  () => link.connected.value,
  (on, was) => {
    if (on && !was) open.value = true;
    if (!on) open.value = false;
  },
);

function name(): string {
  return props.name.trim() || "Controle (app)";
}

function connectPasted(): void {
  if (pasted.value.trim()) void link.connect(pasted.value, name());
}

async function leave(): Promise<void> {
  open.value = false;
  await link.leave();
}
</script>

<template>
  <!-- A tela de controle fica fora do painel: o recorte (clip-path) do painel cortaria a tela cheia. -->
  <div class="direct-wrap">
  <section class="panel direct" aria-labelledby="direct-title">
    <div class="panel__inner">
      <h2 id="direct-title" class="label">🎮 Modo controle</h2>

      <template v-if="link.connected.value">
        <p class="direct__state">
          <strong>{{ status?.slot ? `P${status.slot}` : "Controle" }}</strong>
          no PC {{ status?.host }}
          <span v-if="phase === 'reconnecting'" class="direct__muted"> · reconectando…</span>
        </p>
        <div class="direct__actions">
          <button class="btn" type="button" :disabled="blocked" @click="open = true">Abrir controle</button>
          <button class="btn btn--ghost" type="button" @click="leave">Desconectar</button>
        </div>
      </template>

      <template v-else>
        <p class="direct__text">
          Use este aparelho só como controle do PC, sem criar conta nem entrar na sala de alguém. No PC, clique em
          <strong>Conectar Controle Celular</strong> e leia o QR Code.
        </p>
        <button class="btn" type="button" :disabled="busy" @click="link.scan(name())">
          {{ link.scanning.value ? "Lendo…" : phase === "connecting" ? "Conectando…" : "📷 Ler QR Code do controle" }}
        </button>
        <form class="direct__paste" @submit.prevent="connectPasted">
          <input
            v-model="pasted"
            class="input"
            type="url"
            inputmode="url"
            autocomplete="off"
            spellcheck="false"
            maxlength="512"
            placeholder="ou cole o link do QR Code (http://…)"
            aria-label="Link do QR Code do controle"
          />
          <button class="btn btn--ghost" type="submit" :disabled="busy || !pasted.trim()">Conectar</button>
        </form>
      </template>

      <p v-if="link.error.value" class="direct__error" role="alert">{{ link.error.value }}</p>
      <p v-else-if="!link.connected.value && (phase === 'error' || phase === 'ended') && status?.message" class="direct__muted">
        {{ status.message }}
      </p>
    </div>
  </section>

  <ControllerView
    v-if="open && !blocked && controllerStatus && link.connected.value"
    :status="controllerStatus"
    direct
    @close="open = false"
    @leave="leave"
  />
  </div>
</template>

<style scoped>
.direct__text,
.direct__state {
  margin: var(--space-3) 0;
}

.direct__muted {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.direct__actions,
.direct__paste {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  align-items: center;
}

.direct__paste {
  margin-top: var(--space-3);
}

.direct__paste .input {
  flex: 1 1 200px;
  min-width: 0;
  padding: var(--space-2) var(--space-3);
  font: inherit;
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  color: var(--text);
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: var(--radius);
}

.direct__error {
  margin-top: var(--space-3);
  color: var(--danger);
}
</style>
