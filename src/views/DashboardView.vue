<script setup lang="ts">
import { computed } from "vue";
import type { PublicIdentity } from "../types";
import ThemeToggle from "../components/ThemeToggle.vue";
import ServerStatusCard from "../components/ServerStatusCard.vue";
import PairingDialog from "../components/PairingDialog.vue";
import PlayerSlots from "../components/PlayerSlots.vue";
import { useControllers } from "../composables/useControllers";

const props = defineProps<{ identity: PublicIdentity }>();

const fingerprint = computed(() => props.identity.publicKey.slice(0, 16));
const { snapshot, error, disconnect, move } = useControllers();
</script>

<template>
  <div class="dashboard">
    <header class="dashboard__header">
      <span class="brand">Play Together Anywhere</span>
      <ThemeToggle />
    </header>

    <div class="dashboard__top">
      <section class="panel" aria-labelledby="identity-title">
        <div class="panel__inner identity">
          <h2 id="identity-title" class="label">Sua identidade</h2>
          <p class="identity__name">{{ identity.displayName }}</p>
          <p class="identity__key">
            <span class="label">Impressão digital</span>
            <code>{{ fingerprint }}</code>
          </p>
        </div>
      </section>

      <ServerStatusCard />
    </div>

    <div class="dashboard__actions">
      <PairingDialog :snapshot="snapshot" />
    </div>

    <PlayerSlots :snapshot="snapshot" :error="error" @move="move" @disconnect="disconnect" />
  </div>
</template>

<style scoped>
.dashboard {
  display: grid;
  gap: var(--space-5);
  width: min(960px, 100%);
}

.dashboard__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.dashboard__top {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
  gap: var(--space-5);
}

.dashboard__actions {
  display: flex;
  justify-content: center;
}

.brand {
  font-weight: 700;
  letter-spacing: 0.04em;
  color: var(--accent-bright);
}

.identity__name {
  margin: var(--space-3) 0;
  font-size: var(--text-xl);
  font-weight: 700;
  word-break: break-all;
}

.identity__key {
  display: flex;
  align-items: center;
  gap: var(--space-3);
}

code {
  font-family: var(--font-mono);
  color: var(--text-muted);
}
</style>
