<script setup lang="ts">
import { computed } from "vue";
import { useServerStatus } from "../composables/useServerStatus";

const { status } = useServerStatus();

const state = computed<"checking" | "online" | "offline">(() =>
  status.value === null ? "checking" : status.value.running ? "online" : "offline",
);

const text = computed(() => {
  if (state.value === "checking") return "Verificando…";
  if (state.value === "online") return "Online";
  return "Offline";
});
</script>

<template>
  <section class="panel" aria-labelledby="server-title">
    <div class="panel__inner">
      <h2 id="server-title" class="label">Servidor local</h2>
      <p class="status" role="status">
        <span class="dot" :class="`dot--${state}`" aria-hidden="true"></span>
        {{ text }}
      </p>
      <p v-if="status?.address" class="detail">{{ status.address }}</p>
      <p v-if="status?.error" class="detail detail--error">{{ status.error }}</p>
    </div>
  </section>
</template>

<style scoped>
.status {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin-top: var(--space-3);
  font-size: var(--text-lg);
  font-weight: 600;
}

.dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: var(--text-muted);
}

.dot--online {
  background: var(--ok);
  box-shadow: 0 0 8px var(--ok);
}

.dot--offline {
  background: var(--danger);
}

.detail {
  margin-top: var(--space-2);
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.detail--error {
  color: var(--danger);
}
</style>
