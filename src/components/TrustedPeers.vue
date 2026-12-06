<script setup lang="ts">
import type { TrustedPeer } from "../types";

defineProps<{ peers: TrustedPeer[] }>();
const emit = defineEmits<{ untrust: [publicKey: string] }>();

function when(seconds: number): string {
  return seconds ? new Date(seconds * 1000).toLocaleDateString() : "—";
}
</script>

<template>
  <section class="panel" aria-labelledby="trusted-title">
    <div class="panel__inner trusted">
      <h2 id="trusted-title" class="label">Amigos confiáveis</h2>
      <p v-if="!peers.length" class="hint">
        Ninguém ainda. Ao aceitar um pedido, marque "Confiar neste amigo" para ele entrar sem pedir da próxima vez.
      </p>
      <ul v-else class="list">
        <li v-for="p in peers" :key="p.id.publicKey">
          <div class="who">
            <strong>{{ p.id.nick }}#{{ p.id.tag }}</strong>
            <span class="hint">última vez em {{ when(p.lastSeen) }} · <code>{{ p.id.publicKey.slice(0, 16) }}</code></span>
          </div>
          <button class="btn btn--ghost" type="button" @click="emit('untrust', p.id.publicKey)">Remover</button>
        </li>
      </ul>
    </div>
  </section>
</template>

<style scoped>
.trusted {
  display: grid;
  gap: var(--space-3);
}

.list {
  display: grid;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  list-style: none;
}

.list li {
  display: flex;
  gap: var(--space-3);
  align-items: center;
  justify-content: space-between;
}

.who {
  display: grid;
  min-width: 0;
  word-break: break-all;
}

.hint {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

code {
  font-family: var(--font-mono);
}

.btn--ghost {
  padding: var(--space-1) var(--space-3);
  font-size: var(--text-sm);
}
</style>
