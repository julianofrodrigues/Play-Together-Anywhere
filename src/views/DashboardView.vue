<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { PublicIdentity } from "../types";
import ThemeToggle from "../components/ThemeToggle.vue";
import ServerStatusCard from "../components/ServerStatusCard.vue";
import PairingDialog from "../components/PairingDialog.vue";
import PlayerSlots from "../components/PlayerSlots.vue";
import InviteDialog from "../components/InviteDialog.vue";
import JoinRequestCards from "../components/JoinRequestCards.vue";
import FriendRoom from "../components/FriendRoom.vue";
import TrustedPeers from "../components/TrustedPeers.vue";
import { useControllers } from "../composables/useControllers";
import { usePeers } from "../composables/usePeers";
import { useFriend } from "../composables/useFriend";
import StreamPanel from "../components/StreamPanel.vue";
import StreamPlayer from "../components/StreamPlayer.vue";
import StreamSetupDialog from "../components/StreamSetupDialog.vue";
import { useStream } from "../composables/useStream";
import ControllerView from "./ControllerView.vue";
import RemotePlayView from "./RemotePlayView.vue";
import { isMobile } from "../composables/usePlatform";
import { useControllerSession } from "../composables/useControllerSession";

const props = defineProps<{ identity: PublicIdentity }>();

const fingerprint = computed(() => props.identity.publicKey.slice(0, 16));
const { snapshot, error, disconnect, move } = useControllers();
const peers = usePeers();
const friend = useFriend();
const stream = useStream();

/**
 * Player da transmissão recebida: fechado, aberto ou minimizado (Esc, com a
 * conexão ainda aberta). Fecha sozinho se a transmissão acabar do outro lado.
 */
const viewer = ref<"closed" | "open" | "minimized">("closed");
const incoming = computed(() => stream.snapshot.value?.incoming ?? null);
const playerKey = computed(() => (incoming.value ? `${incoming.value.sid}-${incoming.value.offer}` : ""));
watch(incoming, (inc) => {
  if (!inc || inc.phase === "left") viewer.value = "closed";
  // Resposta a "Voltar à transmissão" ou "Reconectar": abre direto, sem o aviso.
  else if (inc.phase === "offered" && inc.rejoin) viewer.value = "open";
});

const setup = ref<InstanceType<typeof StreamSetupDialog> | null>(null);

/**
 * (v0.5.2) Celular: ao entrar na sala de um amigo, a tela de controle abre sozinha. Ela pode ser
 * fechada (a conexão continua) e reaberta pelo painel da sala. No Desktop nada disso existe.
 */
const controllerOpen = ref(false);
if (isMobile) {
  useControllerSession(friend.status, friend.connected);
  watch(friend.connected, (isConnected) => (controllerOpen.value = isConnected), { immediate: true });
}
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
      <InviteDialog
        :snapshot="peers.snapshot.value"
        :create="peers.createInvite"
        :cancel="peers.cancelInvite"
        :submit-answer="peers.submitAnswer"
      />
    </div>

    <p v-if="peers.error.value" class="dashboard__error" role="alert">{{ peers.error.value }}</p>

    <PlayerSlots :snapshot="snapshot" :error="error" @move="move" @disconnect="disconnect" />

    <div class="dashboard__top">
      <TrustedPeers :peers="peers.snapshot.value?.trusted ?? []" @untrust="peers.untrust" />
      <FriendRoom
        :status="friend.status.value"
        :hosts="friend.hosts.value"
        :error="friend.error.value"
        :busy="friend.busy.value"
        :active="friend.active.value"
        @join="friend.join"
        @leave="friend.leave"
        @reconnect="friend.reconnect"
        @forget="friend.forget"
        @open-controller="controllerOpen = true"
      />
    </div>

    <StreamPanel
      :snapshot="stream.snapshot.value"
      :error="stream.error.value"
      :busy="stream.busy.value"
      :minimized="viewer === 'minimized'"
      @setup="setup?.open()"
      @stop="stream.stop"
      @invite="stream.invite"
      @watch="viewer = 'open'"
      @refuse="stream.refuse"
      @restore="viewer = 'open'"
      @rejoin="stream.rejoin"
      @dismiss="stream.dismiss"
      @clear-notice="stream.clearNotice"
    />

    <StreamSetupDialog
      ref="setup"
      :links="stream.snapshot.value?.links ?? []"
      :load-sources="stream.sources"
      @start="stream.start"
    />

    <JoinRequestCards :pending="peers.snapshot.value?.pending ?? []" @decide="peers.decide" />

    <StreamPlayer
      v-if="!isMobile && viewer !== 'closed' && incoming && incoming.phase !== 'left'"
      :key="playerKey"
      :incoming="incoming"
      :minimized="viewer === 'minimized'"
      @minimize="viewer = 'minimized'"
      @left="viewer = 'closed'"
    />

    <!-- (v0.5.3) Celular: o jogo do PC em tela cheia, com controle virtual ou manete física. -->
    <RemotePlayView
      v-if="isMobile && viewer !== 'closed' && incoming && incoming.phase !== 'left'"
      :key="`rp-${playerKey}`"
      :incoming="incoming"
      :slot="friend.status.value?.slot ?? null"
      @left="viewer = 'closed'"
    />

    <ControllerView
      v-if="isMobile && controllerOpen && friend.connected.value && friend.status.value && viewer === 'closed'"
      :status="friend.status.value"
      @close="controllerOpen = false"
      @leave="friend.leave"
    />

    <button
      v-if="viewer === 'minimized' && incoming"
      class="btn back-pill"
      type="button"
      @click="viewer = 'open'"
    >
      ▶ Voltar à transmissão de {{ incoming.peer }}
    </button>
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
  flex-wrap: wrap;
  gap: var(--space-3);
  justify-content: center;
}

/* Sempre visível enquanto o player está minimizado. */
.back-pill {
  position: fixed;
  bottom: var(--space-4);
  left: 50%;
  z-index: 90;
  transform: translateX(-50%);
  box-shadow: var(--glow);
}

.dashboard__error {
  text-align: center;
  color: var(--danger);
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
