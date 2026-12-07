<script setup lang="ts">
import { onMounted } from "vue";
import { useIdentity } from "./composables/useIdentity";
import { startDeepLinks } from "./composables/useInviteIntake";
import AppFooter from "./components/AppFooter.vue";
import OnboardingView from "./views/OnboardingView.vue";
import DashboardView from "./views/DashboardView.vue";

const { phase, identity, error, busy, load, create } = useIdentity();

onMounted(() => {
  // (v0.5.1) Celular: escuta Deep Links (App Link, Universal Link, pta1:). No Desktop não faz nada.
  void startDeepLinks();
  void load();
});
</script>

<template>
  <div class="app">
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

    <!-- (v0.4.4) Assinatura e versão, embaixo de todas as telas. -->
    <AppFooter />
  </div>
</template>

<style scoped>
/* (v0.4.4) Coluna: o conteúdo ocupa o espaço livre e o rodapé fica no fim. */
.app {
  display: flex;
  flex-direction: column;
  min-height: 100%;
}

.shell {
  display: flex;
  flex: 1;
  align-items: center;
  justify-content: center;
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
