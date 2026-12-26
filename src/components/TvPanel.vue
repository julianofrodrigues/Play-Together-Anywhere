<script setup lang="ts">
import { computed } from "vue";
import { useTv } from "../composables/useTv";

/**
 * (v0.6.0) TV na mesma rede. Mostra o endereço para digitar no navegador da TV, os pedidos
 * (com o código que aparece na TV) e as TVs conectadas. Depois de aceita, a TV aparece em
 * "📺 Transmitir > Para quem", como um amigo.
 */
const props = defineProps<{
  /** Há uma transmissão sua agora (a TV aceita já entra nela). */
  broadcasting: boolean;
}>();

const tv = useTv();
const mainUrl = computed(() => tv.urls.value[0] ?? null);
const routeText = { webrtc: "WebRTC (menor atraso)", mse: "rota compatível (MSE)" } as const;
</script>

<template>
  <section class="panel" aria-labelledby="tv-title">
    <div class="panel__inner tv">
      <h2 id="tv-title" class="label">📺 TV</h2>
      <p class="hint">
        No navegador da TV (na mesma rede do PC), digite:
        <strong v-if="mainUrl" class="url">{{ mainUrl }}</strong>
        <span v-else class="warn">o servidor local não está rodando.</span>
      </p>
      <p v-if="tv.urls.value.length > 1" class="hint">Outras redes deste PC: {{ tv.urls.value.slice(1).join(" · ") }}</p>
      <p class="hint">
        A TV mostra um código. Confira se é o mesmo daqui e clique em <strong>Aceitar</strong>. Depois escolha a TV em
        <strong>📺 Transmitir</strong>{{ props.broadcasting ? " (ou ela entra na transmissão atual sozinha)" : "" }}.
      </p>

      <ul v-if="tv.snapshot.value.pending.length" class="list" aria-label="TVs pedindo para assistir">
        <li v-for="p in tv.snapshot.value.pending" :key="p.id" class="pending" role="alert">
          <div class="who">
            <strong>{{ p.name }} quer assistir</strong>
            <span class="hint">Código <strong class="code">{{ p.code }}</strong> · {{ p.address }} · {{ routeText[p.route] }}</span>
          </div>
          <div class="actions">
            <button class="btn" type="button" @click="tv.decide(p.id, true)">Aceitar</button>
            <button class="btn btn--ghost" type="button" @click="tv.decide(p.id, false)">Recusar</button>
          </div>
        </li>
      </ul>

      <ul v-if="tv.snapshot.value.tvs.length" class="list" aria-label="TVs conectadas">
        <li v-for="t in tv.snapshot.value.tvs" :key="t.id">
          <div class="who">
            <strong>📺 {{ t.name }}</strong>
            <span class="hint">{{ t.address }} · {{ routeText[t.route] }}</span>
          </div>
          <button class="btn btn--ghost" type="button" @click="tv.disconnect(t.id)">Desconectar</button>
        </li>
      </ul>
      <p v-else-if="!tv.snapshot.value.pending.length" class="hint">Nenhuma TV conectada.</p>

      <p v-if="tv.error.value" class="warn" role="alert">{{ tv.error.value }}</p>
    </div>
  </section>
</template>

<style scoped>
.tv {
  display: grid;
  gap: var(--space-3);
}

.url {
  font-family: var(--font-mono);
  color: var(--accent-bright);
  user-select: all;
  word-break: break-all;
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
  flex-wrap: wrap;
  gap: var(--space-3);
  align-items: center;
  justify-content: space-between;
}

.pending {
  padding: var(--space-2) var(--space-3);
  box-shadow: inset 0 0 0 2px var(--accent-bright);
}

.who {
  display: grid;
  gap: var(--space-1);
  min-width: 0;
}

.code {
  font-family: var(--font-mono);
  font-size: var(--text-lg);
  letter-spacing: 0.1em;
  color: var(--accent-bright);
}

.actions {
  display: flex;
  gap: var(--space-2);
}

.hint {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.warn {
  font-size: var(--text-sm);
  color: var(--danger);
}

.btn--ghost {
  padding: var(--space-1) var(--space-3);
  font-size: var(--text-sm);
}
</style>
