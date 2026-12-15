<script setup lang="ts">
import { computed, ref } from "vue";
import ThemeToggle from "../components/ThemeToggle.vue";
import DirectController from "../components/mobile/DirectController.vue";
import { isMobile } from "../composables/usePlatform";

// Mantém em sincronia com `validate_nick` em src-tauri/src/identity.rs.
const NICK_MIN = 3;
const NICK_MAX = 20;
const NICK_PATTERN = /^[\p{L}\p{N}_-]+$/u;

defineProps<{ busy: boolean; error: string | null }>();
const emit = defineEmits<{ submit: [nick: string] }>();

const nick = ref("");
const trimmed = computed(() => nick.value.trim());
const valid = computed(
  () =>
    [...trimmed.value].length >= NICK_MIN &&
    [...trimmed.value].length <= NICK_MAX &&
    NICK_PATTERN.test(trimmed.value),
);

function onSubmit(): void {
  if (valid.value) emit("submit", trimmed.value);
}
</script>

<template>
  <div class="onboarding-wrap">
  <section class="panel onboarding" aria-labelledby="onboarding-title">
    <form class="panel__inner" @submit.prevent="onSubmit">
      <div class="onboarding__top">
        <h1 id="onboarding-title" class="onboarding__title">Bem-vindo</h1>
        <ThemeToggle />
      </div>
      <p class="onboarding__text">
        Escolha um Nick. Um número de 4 dígitos e suas chaves de segurança serão gerados e
        guardados com segurança neste computador.
      </p>

      <label class="label" for="nick">Nick</label>
      <input
        id="nick"
        v-model="nick"
        class="input"
        type="text"
        autocomplete="off"
        spellcheck="false"
        :maxlength="NICK_MAX"
        :disabled="busy"
        aria-describedby="nick-hint"
      />
      <p id="nick-hint" class="hint">
        {{ NICK_MIN }} a {{ NICK_MAX }} caracteres: letras, números, "_" ou "-".
      </p>

      <p v-if="error" class="error" role="alert">{{ error }}</p>

      <button class="btn" type="submit" :disabled="!valid || busy">
        {{ busy ? "Criando…" : "Criar identidade" }}
      </button>
    </form>
  </section>

  <!-- (v0.5.6) Celular: dá para usar só como controle do PC, sem criar a identidade. -->
  <DirectController v-if="isMobile" class="onboarding" />
  </div>
</template>

<style scoped>
.onboarding-wrap {
  display: grid;
  gap: var(--space-5);
  justify-items: center;
  width: min(480px, 100%);
}

.onboarding {
  width: min(480px, 100%);
}

.onboarding__top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-3);
}

.onboarding__title {
  font-size: var(--text-xl);
}

.onboarding__text {
  margin-bottom: var(--space-5);
  color: var(--text-muted);
}

.input {
  display: block;
  width: 100%;
  margin: var(--space-2) 0;
  padding: var(--space-3);
  font: inherit;
  color: var(--text);
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: var(--radius);
}

.input:focus {
  border-color: var(--accent-bright);
}

.hint {
  margin-bottom: var(--space-4);
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.error {
  margin-bottom: var(--space-4);
  color: var(--danger);
}
</style>
