<script setup lang="ts">
import { computed, ref } from "vue";
import type { FriendStatus, KnownHost } from "../types";
import ConnectionBadge from "./ConnectionBadge.vue";
import { useInviteIntake } from "../composables/useInviteIntake";
import { inviteHostName } from "../composables/deepLink";
import { isMobile } from "../composables/usePlatform";

const props = defineProps<{
  status: FriendStatus | null;
  hosts: KnownHost[];
  error: string | null;
  busy: boolean;
  active: boolean;
  /** (v0.5.4) Só no celular: o dono da sala está transmitindo para este aparelho. */
  canPlay?: boolean;
}>();
const emit = defineEmits<{
  join: [link: string];
  leave: [];
  reconnect: [publicKey: string];
  forget: [publicKey: string];
  /** (v0.5.2) Só no celular: "Usar só como controle". */
  openController: [];
  /** (v0.5.4) Só no celular: "Jogar com a tela" (Remote Play). */
  play: [];
}>();

const link = ref("");
const copied = ref(false);
const intake = useInviteIntake();
const incomingHost = computed(() => (intake.pending.value ? inviteHostName(intake.pending.value) : null));

function acceptIncoming(): void {
  const value = intake.pending.value;
  if (!value) return;
  intake.clear();
  emit("join", value);
}

const showStatus = computed(() => props.status !== null && props.status.phase !== "idle");
const failed = computed(() => props.status?.phase === "error" || props.status?.phase === "rejected");

function submit(): void {
  const value = link.value.trim();
  if (!value) return;
  emit("join", value);
  link.value = "";
}

async function copyCode(): Promise<void> {
  const code = props.status?.answerCode;
  if (!code) return;
  try {
    await navigator.clipboard.writeText(code);
    copied.value = true;
    setTimeout(() => (copied.value = false), 2000);
  } catch {
    /* o código continua visível para copiar à mão */
  }
}
</script>

<template>
  <section class="panel" aria-labelledby="room-title">
    <div class="panel__inner room">
      <h2 id="room-title" class="label">Entrar na sala de um amigo</h2>

      <form class="room__form" @submit.prevent="submit">
        <label class="visually-hidden" for="room-link">Link de convite</label>
        <input
          id="room-link"
          v-model="link"
          class="input"
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder="Cole aqui o link de convite (pta1:…)"
          :disabled="active"
        />
        <button class="btn" type="submit" :disabled="active || busy || !link.trim()">Entrar</button>
      </form>

      <!-- (v0.5.1) Celular: ler o QR Code do convite pela câmera. No Desktop este bloco não aparece. -->
      <div v-if="intake.canScan" class="scan">
        <button class="btn btn--ghost" type="button" :disabled="active || busy || intake.scanning.value" @click="intake.scanQr">
          <span aria-hidden="true">📷</span>
          {{ intake.scanning.value ? "Lendo…" : "Ler QR Code do convite" }}
        </button>
        <p v-if="intake.scanError.value" class="error" role="alert">{{ intake.scanError.value }}</p>
      </div>

      <!-- (v0.5.1) Convite recebido por Deep Link ou QR Code: só entra depois que o usuário confirma. -->
      <div v-if="intake.pending.value" class="incoming" role="status">
        <p>
          Convite recebido<template v-if="incomingHost"> de <strong>{{ incomingHost }}</strong></template>.
        </p>
        <div class="incoming__actions">
          <button class="btn" type="button" :disabled="active || busy" @click="acceptIncoming">Entrar na sala</button>
          <button class="btn btn--ghost" type="button" @click="intake.clear()">Descartar</button>
        </div>
        <p v-if="active" class="hint">Saia da sala atual para usar este convite.</p>
      </div>

      <p v-if="error" class="error" role="alert">{{ error }}</p>

      <div v-if="showStatus && status" class="state" :class="{ 'state--failed': failed }" role="status">
        <p class="state__head">
          <ConnectionBadge v-if="status.phase === 'connected'" :link="status.route" />
          <strong v-if="status.host">{{ status.host }}</strong>
          <span v-if="status.slot" class="slot">P{{ status.slot }}</span>
        </p>
        <p>{{ status.message }}</p>

        <div v-if="status.phase === 'awaitingHost' && status.answerCode" class="answer">
          <label class="label" for="answer-out">Código de resposta (envie ao dono do PC)</label>
          <textarea id="answer-out" class="code" readonly rows="4" :value="status.answerCode" @focus="($event.target as HTMLTextAreaElement).select()" />
          <button class="btn" type="button" @click="copyCode">{{ copied ? "Copiado ✓" : "Copiar código" }}</button>
        </div>

        <p v-if="status.phase === 'connected' && !isMobile" class="label">
          Ligue uma manete a este computador e aperte um botão: ela passa a controlar o jogo no PC do seu amigo.
        </p>

        <!--
          (v0.5.4) Celular: lobby. Depois de conectar, o usuário escolhe como jogar; nada abre sozinho.
          "Jogar com a tela" só fica disponível quando o PC está transmitindo para este aparelho.
        -->
        <div v-if="isMobile && status.phase === 'connected'" class="lobby" role="group" aria-label="Como jogar">
          <p class="label">Como você quer jogar?</p>
          <div class="lobby__choices">
            <button class="btn lobby__choice" type="button" :disabled="!canPlay" @click="emit('play')">
              <span aria-hidden="true">📺</span>
              <span>
                <strong>Jogar com a tela</strong>
                <small>O jogo do PC aparece aqui, com o controle por cima.</small>
              </span>
            </button>
            <button class="btn btn--ghost lobby__choice" type="button" @click="emit('openController')">
              <span aria-hidden="true">🎮</span>
              <span>
                <strong>Usar só como controle</strong>
                <small>Você olha a tela do PC; o celular vira a manete.</small>
              </span>
            </button>
          </div>
          <p v-if="!canPlay" class="hint">
            Para jogar com a tela, o dono do PC precisa clicar em <strong>📺 Transmitir</strong> e escolher este aparelho.
          </p>
        </div>
        <button v-if="active" class="btn btn--ghost" type="button" @click="emit('leave')">
          {{ status.phase === "connected" ? "Sair da sala" : "Cancelar" }}
        </button>
      </div>

      <div v-if="hosts.length" class="known">
        <h3 class="label">Salas em que você já entrou</h3>
        <p class="hint">Na mesma rede local, entra de novo sem convite se o dono do PC marcou você como confiável.</p>
        <ul class="known__list">
          <li v-for="h in hosts" :key="h.id.publicKey">
            <span class="known__name">{{ h.id.nick }}#{{ h.id.tag }}</span>
            <button class="btn btn--ghost" type="button" :disabled="active || busy" @click="emit('reconnect', h.id.publicKey)">
              Reconectar
            </button>
            <button class="btn btn--ghost" type="button" :disabled="busy" @click="emit('forget', h.id.publicKey)">
              Esquecer
            </button>
          </li>
        </ul>
      </div>
    </div>
  </section>
</template>

<style scoped>
.room {
  display: grid;
  gap: var(--space-3);
}

.room__form {
  display: flex;
  gap: var(--space-2);
}

.input,
.code {
  width: 100%;
  padding: var(--space-2);
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  color: var(--text);
  background: var(--surface-raised);
  border: 1px solid var(--border-strong);
}

.code {
  resize: none;
  word-break: break-all;
}

.state {
  display: grid;
  gap: var(--space-2);
  padding: var(--space-3);
  background: var(--surface-raised);
  box-shadow: inset 0 0 0 1px var(--border);
}

.state--failed {
  box-shadow: inset 0 0 0 1px var(--danger);
}

.state__head {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  align-items: center;
}

.slot {
  font-weight: 700;
  color: var(--accent-bright);
}

.answer {
  display: grid;
  gap: var(--space-2);
}

.hint {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.known__list {
  display: grid;
  gap: var(--space-2);
  margin: var(--space-2) 0 0;
  padding: 0;
  list-style: none;
}

.known__list li {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  align-items: center;
}

.known__name {
  flex: 1;
  min-width: 140px;
  font-weight: 600;
  word-break: break-all;
}

.btn--ghost {
  padding: var(--space-1) var(--space-3);
  font-size: var(--text-sm);
}

.error {
  color: var(--danger);
}

.scan {
  display: grid;
  gap: var(--space-2);
}

.lobby {
  display: grid;
  gap: var(--space-2);
}

.lobby__choices {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: var(--space-2);
}

.lobby__choice {
  align-items: flex-start;
  min-height: 64px;
  text-align: left;
}

.lobby__choice span:last-child {
  display: grid;
  gap: 2px;
}

.lobby__choice small {
  font-weight: 400;
  opacity: 0.85;
}

.incoming {
  display: grid;
  gap: var(--space-2);
  padding: var(--space-3);
  background: var(--surface-raised);
  box-shadow: inset 0 0 0 1px var(--accent);
}

.incoming__actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
}
</style>
