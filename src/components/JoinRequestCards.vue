<script setup lang="ts">
import { reactive } from "vue";
import type { PendingRequest } from "../types";
import ConnectionBadge from "./ConnectionBadge.vue";

defineProps<{ pending: PendingRequest[] }>();
const emit = defineEmits<{ decide: [id: number, accept: boolean, trust: boolean] }>();

/** "Confiar neste amigo" por cartão. Começa desligado: salvar o par é uma escolha do usuário. */
const trust = reactive<Record<number, boolean>>({});
</script>

<template>
  <div v-if="pending.length" class="cards" role="region" aria-label="Pedidos de entrada">
    <article v-for="p in pending" :key="p.id" class="card panel" role="alertdialog" :aria-labelledby="`req-${p.id}`">
      <div class="panel__inner card__inner">
        <p class="label">Pedido de entrada</p>
        <p :id="`req-${p.id}`" class="card__name">{{ p.displayName }}</p>
        <p class="card__meta">
          <ConnectionBadge :link="p.link" />
          <span>
            Impressão digital <code>{{ p.fingerprint }}</code>
          </span>
        </p>
        <label class="card__trust">
          <input v-model="trust[p.id]" type="checkbox" />
          Confiar neste amigo (próximas vezes ele entra sem pedir)
        </label>
        <div class="card__actions">
          <button class="btn" type="button" @click="emit('decide', p.id, true, trust[p.id] === true)">Aceitar</button>
          <button class="btn btn--ghost" type="button" @click="emit('decide', p.id, false, false)">Recusar</button>
        </div>
      </div>
    </article>
  </div>
</template>

<style scoped>
.cards {
  position: fixed;
  top: var(--space-4);
  right: var(--space-4);
  z-index: 50;
  display: grid;
  gap: var(--space-3);
  width: min(360px, calc(100vw - 32px));
}

.card {
  box-shadow: var(--glow);
}

.card__inner {
  display: grid;
  gap: var(--space-2);
}

.card__name {
  font-size: var(--text-lg);
  font-weight: 700;
  word-break: break-all;
}

.card__meta {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  align-items: center;
  font-size: var(--text-sm);
  color: var(--text-muted);
}

code {
  font-family: var(--font-mono);
}

.card__trust {
  display: flex;
  gap: var(--space-2);
  align-items: flex-start;
  font-size: var(--text-sm);
}

.card__actions {
  display: flex;
  gap: var(--space-3);
}
</style>
