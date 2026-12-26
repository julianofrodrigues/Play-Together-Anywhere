<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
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
import TvPanel from "../components/TvPanel.vue";
import { useStream } from "../composables/useStream";
import ControllerView from "./ControllerView.vue";
import DirectController from "../components/mobile/DirectController.vue";
import RemotePlayView from "./RemotePlayView.vue";
import { isMobile } from "../composables/usePlatform";
import { access, refreshAccess } from "../composables/useScreenCapture";
import { useHubMobile } from "../composables/useHubMobile";
import { useControllerSession } from "../composables/useControllerSession";
import { useTheme } from "../composables/useTheme";
import logoDark from "../assets/brand/logo-dark.png";
import logoLight from "../assets/brand/logo-light.png";

const props = defineProps<{ identity: PublicIdentity }>();

// Logotipo do topo: vermelho no tema escuro, verde no claro.
const { theme } = useTheme();
const brandLogo = computed(() => (theme.value === "light-xbox360" ? logoLight : logoDark));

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
 * (v0.5.5) Hub do celular sem painel próprio: enquanto este celular transmite a própria tela, o P1
 * fica com ele e, se o serviço de Acessibilidade estiver ligado, os botões dos outros jogadores
 * tocam a tela. Ao fim da transmissão tudo volta ao normal.
 */
if (isMobile) {
  const hub = useHubMobile();
  const hosting = computed(() => stream.snapshot.value?.outgoing?.device === true);
  watch(
    [hosting, () => access.value.enabled],
    ([on, enabled]) => {
      void hub.set(on, on && enabled);
    },
    { immediate: true },
  );
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") void refreshAccess();
  });
  void refreshAccess();
}

/**
 * (v0.5.4) Celular: ao entrar na sala de um amigo, o app fica no lobby. O usuário escolhe no
 * painel da sala entre **Jogar com a tela** (Remote Play, se o PC estiver transmitindo) e **Usar
 * só como controle**. Antes (v0.5.2) a tela de controle abria sozinha. A sessão de controle
 * (manete nativa, tela bloqueada) continua ligada à conexão, não à tela aberta.
 */
const controllerOpen = ref(false);
if (isMobile) {
  useControllerSession(friend.status, friend.connected);
  watch(friend.connected, (isConnected) => {
    if (!isConnected) controllerOpen.value = false;
  });
}

/** (v0.5.4) Há uma transmissão para este aparelho (nova, ou deixada para voltar depois). */
const canPlay = computed(() => incoming.value !== null);

/** (v0.5.4) "Jogar com a tela": abre o player, ou pede a conexão de novo se você tinha saído. */
function playWithScreen(): void {
  const inc = incoming.value;
  if (!inc) return;
  controllerOpen.value = false;
  // Oferta nova: abre direto. Já usada (saiu, ou o player fechou): pede uma conexão nova, e o
  // player abre sozinho quando ela chegar (`incoming.rejoin`).
  if (inc.phase === "offered") viewer.value = "open";
  else void stream.rejoin(inc.sid);
}

/**
 * (v0.5.4) Sem barra de rolagem enquanto a transmissão (ou a tela de controle) ocupa a tela:
 * em telas menores, como a de um notebook, ela aparecia na lateral por cima do jogo.
 */
const fullscreenView = computed(
  () => (viewer.value === "open" && incoming.value !== null && incoming.value.phase !== "left") || (isMobile && controllerOpen.value),
);
watch(
  fullscreenView,
  (on) => {
    document.documentElement.classList.toggle("is-streaming", on);
  },
  { immediate: true },
);
onUnmounted(() => document.documentElement.classList.remove("is-streaming"));
</script>

<template>
  <div class="dashboard" :class="{ 'dashboard--desktop': !isMobile }">
    <!-- Marca e tema acima de tudo, um pouco afastados do topo (sem cabeçalho). -->
    <div class="dashboard__brand">
      <span class="brand">
        <img class="brand__logo" :src="brandLogo" alt="" width="44" height="44" />
        <span class="brand__name">Play Together Anywhere</span>
      </span>
      <ThemeToggle />
    </div>

    <div class="dashboard__top">
      <section class="panel" aria-labelledby="identity-title">
        <div class="panel__inner identity">
          <h2 id="identity-title" class="label">Sua identidade</h2>
          <!-- Nick e #ID separados: se o nick for comprido, o #ID desce para a linha de baixo. -->
          <p class="identity__name" :title="identity.displayName">
            <span class="identity__nick">{{ identity.nick }}</span><span class="identity__tag">#{{ identity.tag }}</span>
          </p>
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

    <!-- (v0.5.6) Celular: modo controle direto pelo QR Code do PC, sem depender da sala de um amigo. -->
    <DirectController
      v-if="isMobile"
      :name="identity.nick"
      :blocked="viewer !== 'closed' || controllerOpen"
    />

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
        :can-play="canPlay"
        @open-controller="controllerOpen = true"
        @play="playWithScreen"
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
      @touch="stream.setTouchControl"
      @profile="stream.setProfile"
      @open-access="refreshAccess(true)"
    />

    <!-- (v0.6.0) TV na mesma rede: página /tv no navegador da TV. -->
    <TvPanel :broadcasting="!!stream.snapshot.value?.outgoing" />

    <StreamSetupDialog
      ref="setup"
      :links="stream.snapshot.value?.links ?? []"
      :load-sources="stream.sources"
      :load-audio-apps="stream.audioApps"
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

.dashboard__top {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
  gap: var(--space-5);
}

/* Marca e tema: primeira linha, com um respiro extra em relação ao topo da janela. */
.dashboard__brand {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  margin-top: var(--space-5);
}

.dashboard__actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  justify-content: center;
}

/*
 * PC: nick em uma linha só. A fonte diminui com a largura do cartão (cabem os 20 caracteres, o
 * máximo do nick) e o #ID desce para a linha de baixo quando os dois juntos não cabem.
 */
.dashboard--desktop .identity {
  container-type: inline-size;
}

.dashboard--desktop .identity__name {
  font-size: min(var(--text-xl), 8cqi);
}

.dashboard--desktop .identity__nick {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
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
  display: inline-flex;
  align-items: center;
  gap: var(--space-3);
  font-weight: 700;
  letter-spacing: 0.04em;
  color: var(--accent-bright);
}

/* O PNG tem fundo escuro, então vira um selo arredondado, sem sombra. */
.brand__logo {
  display: block;
  flex: none;
  width: 44px;
  height: 44px;
  border-radius: 12px;
  object-fit: cover;
}

.identity__name {
  margin: var(--space-3) 0;
  display: flex;
  flex-wrap: wrap;
  font-size: var(--text-xl);
  font-weight: 700;
}

/* O nick só quebra no meio se sozinho não couber numa linha; o #ID nunca se parte. */
.identity__nick {
  min-width: 0;
  overflow-wrap: anywhere;
}

.identity__tag {
  white-space: nowrap;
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
