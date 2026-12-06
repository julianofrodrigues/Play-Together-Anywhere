<script setup lang="ts">
import type { LinkKind } from "../types";

defineProps<{ link: LinkKind | null }>();
</script>

<template>
  <span
    v-if="link"
    class="conn"
    :class="link === 'lan' ? 'conn--lan' : 'conn--net'"
    :title="
      link === 'lan'
        ? 'Os dois aparelhos estão na mesma rede local: conexão direta pelo IP local, sem passar pela Internet.'
        : 'Os aparelhos estão em redes diferentes: conexão ponta a ponta (WebRTC) pela Internet.'
    "
  >
    <span class="conn__dot" aria-hidden="true"></span>
    {{ link === "lan" ? "LAN Direta" : "Internet P2P" }}
  </span>
</template>

<style scoped>
.conn {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  padding: 1px var(--space-2);
  font-size: var(--text-sm);
  font-weight: 600;
  white-space: nowrap;
}

.conn__dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: currentColor;
}

.conn--lan {
  color: var(--ok);
  box-shadow: inset 0 0 0 1px var(--ok);
}

.conn--net {
  color: var(--text);
  box-shadow: inset 0 0 0 1px var(--border-strong);
}

.conn--net .conn__dot {
  background: var(--accent-bright);
}
</style>
