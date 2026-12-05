<script setup lang="ts">
import { onMounted } from "vue";
import { useIdentity } from "./composables/useIdentity";
import OnboardingView from "./views/OnboardingView.vue";
import DashboardView from "./views/DashboardView.vue";

const { phase, identity, error, busy, load, create } = useIdentity();

onMounted(load);
</script>

<template>
  <main class="shell">
    <p v-if="phase === 'loading'" class="label" role="status">Carregando…</p>

    <section v-else-if="phase === 'error'" class="panel notice" role="alert">
      <div class="panel__inner">
        <h1 class="notice__title">Não foi possível acessar sua identidade</h1>
        <p class="notice__text">{{ error }}</p>
        <button class="btn" type="button" @click="load">Tentar novamente</button>
      </div>
    </section>

    <OnboardingView
      v-else-if="phase === 'onboarding'"
      :busy="busy"
      :error="error"
      @submit="create"
    />

    <DashboardView v-else-if="identity" :identity="identity" />
  </main>
</template>

<style scoped>
.shell {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 100%;
  padding: var(--space-5);
}

.notice {
  width: min(480px, 100%);
}

.notice__title {
  margin-bottom: var(--space-3);
  font-size: var(--text-lg);
}

.notice__text {
  margin-bottom: var(--space-4);
  color: var(--text-muted);
}
</style>
