<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { RouteProfile, StreamSnapshot, StreamViewer } from "../types";
import ConnectionBadge from "./ConnectionBadge.vue";
import { isMobile } from "../composables/usePlatform";
import { access, captureNotice, refreshAccess } from "../composables/useScreenCapture";

const props = defineProps<{
  snapshot: StreamSnapshot | null;
  error: string | null;
  busy: boolean;
  /** O player está aberto, mas escondido (Esc). */
  minimized: boolean;
}>();
const emit = defineEmits<{
  setup: [];
  stop: [];
  invite: [linkId: number];
  watch: [];
  refuse: [sid: number];
  restore: [];
  rejoin: [sid: number];
  dismiss: [sid: number];
  clearNotice: [];
  /** (v0.5.5) Liberar ou bloquear o mouse de quem assiste na tela deste celular. */
  touch: [enabled: boolean];
  /** (v0.5.5) Qualidade: automática, rede local ou Internet. */
  profile: [profile: RouteProfile];
  /** (v0.5.5) Abrir a Acessibilidade do sistema (liga o executor de toques). */
  openAccess: [];
}>();

const profiles: { id: RouteProfile; label: string; hint: string }[] = [
  { id: "auto", label: "Automático", hint: "Segue a rota de cada amigo: rede local usa mais taxa, Internet usa menos." },
  { id: "lan", label: "🏠 Rede local", hint: "Taxa alta (20 Mbit/s por amigo). Use no mesmo Wi-Fi." },
  { id: "internet", label: "🌐 Internet", hint: "Taxa baixa (8 Mbit/s por amigo). Use fora de casa ou com Wi-Fi fraco." },
];

const outgoing = computed(() => props.snapshot?.outgoing ?? null);

/**
 * (v0.5.5) Diagnóstico do mouse do PC, só com a permissão ligada: quantos toques chegaram do PC e
 * quantos o Android executou. "Chegou 0" = o PC não está mandando; "executou 0" = o serviço de
 * Acessibilidade não está tocando a tela (o erro dele aparece).
 */
const touchDiag = ref<{ received: number; executed: number; lastError: string | null } | null>(null);
let diagTimer: ReturnType<typeof setInterval> | undefined;
watch(
  () => outgoing.value?.device === true && outgoing.value?.touchControl === true,
  (on) => {
    clearInterval(diagTimer);
    touchDiag.value = null;
    if (!on) return;
    const poll = async () => {
      try {
        touchDiag.value = await invoke("touch_diag");
      } catch {
        /* backend antigo */
      }
      void refreshAccess();
    };
    void poll();
    diagTimer = setInterval(poll, 2000);
  },
  { immediate: true },
);
onUnmounted(() => clearInterval(diagTimer));
const incoming = computed(() => props.snapshot?.incoming ?? null);
/** Aviso "Jogar / Recusar" (não aparece quando a oferta é resposta a "Voltar"). */
const offer = computed(() => (incoming.value?.phase === "offered" && !incoming.value.rejoin ? incoming.value : null));
/** Amigos conectados que ainda não estão na transmissão. */
const others = computed(() => {
  const inside = new Set(outgoing.value?.viewers.map((v) => v.linkId) ?? []);
  return (props.snapshot?.links ?? []).filter((l) => !inside.has(l.id));
});

/** (v0.6.0) Pares que são TVs (página /tv). */
const tvIds = computed(() => new Set((props.snapshot?.links ?? []).filter((l) => l.tv).map((l) => l.id)));

const viewerText: Record<StreamViewer["phase"], string> = {
  invited: "convidado",
  connecting: "conectando…",
  watching: "assistindo",
  left: "saiu",
};
</script>

<template>
  <section class="panel" aria-labelledby="stream-title">
    <div class="panel__inner stream">
      <div class="stream__head">
        <h2 id="stream-title" class="label">Transmissão de tela</h2>
        <button
          v-if="!outgoing"
          class="btn"
          type="button"
          :disabled="busy || !snapshot?.links.length || !snapshot?.canSend"
          :title="snapshot?.canSend ? '' : 'Este aparelho não consegue capturar a tela.'"
          @click="emit('setup')"
        >
          📺 Transmitir
        </button>
        <button v-else class="btn btn--ghost" type="button" :disabled="busy" @click="emit('stop')">⏹ Parar transmissão</button>
      </div>

      <p v-if="!snapshot?.links.length" class="hint">
        Conecte-se com amigos (convite ou "Entrar na sala de um amigo") para transmitir uma janela para eles, ou jogar
        na transmissão deles. Vale nos dois sentidos. Para a TV da casa, veja o painel 📺 TV.
      </p>

      <!-- A sua transmissão -->
      <template v-if="outgoing">
        <p class="status" role="status">
          <strong>{{ outgoing.phase === "live" ? "🔴 Ao vivo" : "Preparando…" }}</strong>
          · {{ outgoing.source }}
          <template v-if="outgoing.phase === 'live'">
            · {{ outgoing.width }}×{{ outgoing.height }} · {{ outgoing.encoder }} ({{ outgoing.hardware ? "GPU" : "software" }})
            · {{ Math.round(outgoing.bitrate / 1_000_000) }} Mbit/s por amigo
          </template>
        </p>
        <!-- (v0.6.0) De onde vem o som, e o estado dele (app excluído encontrado, ou por que está mudo). -->
        <p v-if="outgoing.audio && !outgoing.device" class="hint" role="status">
          🔊 {{ outgoing.audio }}<template v-if="outgoing.audioNote"> · {{ outgoing.audioNote }}</template>
        </p>
        <!-- (v0.5.5) Painel da sala: qualidade (rede local x Internet) e, na tela do celular, o mouse do PC. -->
        <div class="room" role="group" aria-label="Ajustes da transmissão">
          <div class="room__row">
            <span class="label">Qualidade</span>
            <div class="seg" role="radiogroup" aria-label="Qualidade da transmissão">
              <button
                v-for="p in profiles"
                :key="p.id"
                class="seg__btn"
                type="button"
                role="radio"
                :aria-checked="(outgoing.profile ?? 'auto') === p.id"
                :class="{ 'seg__btn--on': (outgoing.profile ?? 'auto') === p.id }"
                :title="p.hint"
                :disabled="busy"
                @click="emit('profile', p.id)"
              >
                {{ p.label }}
              </button>
            </div>
          </div>
          <div v-if="outgoing.device" class="room__row">
            <label class="toggle" :title="'Quem assiste usa o mouse como se fosse o dedo: cliques, arrastar e roda do mouse tocam a tela deste celular.'">
              <input
                type="checkbox"
                :checked="outgoing.touchControl ?? false"
                :disabled="busy"
                @change="emit('touch', ($event.target as HTMLInputElement).checked)"
              />
              <span>🖱️ Permitir que o mouse do PC toque a tela deste celular</span>
            </label>
          </div>
          <p v-if="outgoing.device && outgoing.touchControl && !access.enabled" class="warn" role="alert">
            {{
              access.supported
                ? "Para o mouse tocar a tela, ligue o serviço de Acessibilidade do app."
                : "Este aparelho não executa toques (no iPhone, só dá para assistir e jogar com controles)."
            }}
            <button v-if="access.supported" class="btn btn--ghost btn--tiny" type="button" @click="emit('openAccess')">
              Abrir Acessibilidade
            </button>
          </p>
        </div>
          <p v-if="touchDiag" class="hint" role="status">
            Mouse: {{ touchDiag.received }} toques recebidos do PC · {{ touchDiag.executed }} executados
            <template v-if="touchDiag.lastError"> · erro: {{ touchDiag.lastError }}</template>
          </p>
          <p v-if="touchDiag && access.enabled" class="hint" role="status">
            Android: {{ access.gestSent ?? 0 }} gestos enviados · {{ access.gestDone ?? 0 }} concluídos ·
            {{ access.gestCancelled ?? 0 }} cancelados · {{ access.gestRefused ?? 0 }} recusados
            <template v-if="access.gestIssue"> · {{ access.gestIssue }}</template>
          </p>
        <p v-if="captureNotice" class="hint">{{ captureNotice }}</p>
        <ul class="list" aria-label="Quem está na transmissão">
          <li v-for="v in outgoing.viewers" :key="v.linkId">
            <div class="who">
              <strong>{{ tvIds.has(v.linkId) ? "📺 " : "" }}{{ v.peer }}</strong>
              <span class="hint">
                <ConnectionBadge :link="v.route" />
                <span :class="`phase phase--${v.phase}`">{{ viewerText[v.phase] }}</span>
                <span v-if="v.note">· {{ v.note }}</span>
                <span v-if="v.maxBitrate" title="Perfil escolhido no Remote Play do celular. Vale para todos que assistem.">
                  · pediu até {{ Math.round(v.maxBitrate / 1_000_000) }} Mbit/s
                </span>
                <span
                  v-if="v.autoBitrate"
                  title="A rede deste amigo está perdendo pacotes: a taxa baixou sozinha e sobe de novo quando a rede melhorar. Vale para todos que assistem."
                >
                  · rede: até {{ (v.autoBitrate / 1_000_000).toFixed(1) }} Mbit/s
                </span>
                <span v-if="v.maxWidth" title="Resolução que a tela deste aparelho aproveita.">· tela de {{ v.maxWidth }} px</span>
              </span>
            </div>
            <button v-if="v.phase === 'left'" class="btn btn--ghost" type="button" :disabled="busy" @click="emit('invite', v.linkId)">
              Convidar de novo
            </button>
          </li>
          <li v-for="l in others" :key="`o-${l.id}`">
            <div class="who">
              <strong>{{ l.peer }}</strong>
              <span class="hint"><ConnectionBadge :link="l.route" /> não está na transmissão</span>
            </div>
            <button class="btn btn--ghost" type="button" :disabled="busy" @click="emit('invite', l.id)">Convidar</button>
          </li>
        </ul>
        <p v-if="outgoing.warning" class="warn">{{ outgoing.warning }}</p>
      </template>

      <!-- Pares conectados (sem transmissão sua) -->
      <ul v-else-if="snapshot?.links.length" class="list">
        <li v-for="l in snapshot.links" :key="l.id">
          <div class="who">
            <strong>{{ l.tv ? "📺 " : "" }}{{ l.peer }}</strong>
            <span v-if="l.tv" class="hint">TV aprovada · só assiste</span>
            <span v-else class="hint">
              <ConnectionBadge :link="l.route" />
              {{ l.role === "host" ? "está na sua sala" : "é o dono da sala" }}
            </span>
          </div>
        </li>
      </ul>

      <!-- A transmissão de um amigo para você -->
      <div v-if="incoming && (incoming.phase === 'left' || minimized)" class="back">
        <span>
          <strong>{{ incoming.peer }}</strong> está transmitindo
          <template v-if="minimized"> (player minimizado)</template>.
        </span>
        <button v-if="minimized" class="btn" type="button" @click="emit('restore')">▶ Voltar à transmissão</button>
        <template v-else>
          <button class="btn" type="button" :disabled="busy" @click="emit('rejoin', incoming.sid)">▶ Voltar à transmissão</button>
          <button class="btn btn--ghost" type="button" aria-label="Esconder aviso" @click="emit('dismiss', incoming.sid)">✕</button>
        </template>
      </div>

      <p v-if="error" class="warn" role="alert">{{ error }}</p>
      <p v-if="snapshot?.notice" class="hint notice">
        {{ snapshot.notice }}
        <button class="btn btn--ghost btn--tiny" type="button" @click="emit('clearNotice')">OK</button>
      </p>
    </div>
  </section>

  <div v-if="offer" class="offer" role="region" aria-label="Transmissão recebida">
    <article class="panel offer__card" role="alertdialog" aria-labelledby="offer-title">
      <div class="panel__inner offer__inner">
        <p class="label">Transmissão de tela</p>
        <p id="offer-title" class="offer__name">{{ offer.peer }} quer transmitir para você</p>
        <p v-if="isMobile" class="hint">
          <ConnectionBadge :link="offer.route" /> Remote Play: o jogo abre em tela cheia, deitado. Jogue pelos botões da tela
          ou por uma manete ligada ao celular.
        </p>
        <p v-else class="hint">
          <ConnectionBadge :link="offer.route" /> Abre em tela cheia. Suas manetes passam a controlar o jogo dele.
        </p>
        <div class="offer__actions">
          <!-- (v0.5.4) "Jogar" no PC também (antes "Assistir"), o mesmo nome do app. -->
          <button class="btn" type="button" @click="emit('watch')">{{ isMobile ? "🎮 Jogar no celular" : "🎮 Jogar" }}</button>
          <button class="btn btn--ghost" type="button" @click="emit('refuse', offer.sid)">Recusar</button>
        </div>
      </div>
    </article>
  </div>
</template>

<style scoped>
.stream {
  display: grid;
  gap: var(--space-3);
}

.stream__head {
  display: flex;
  gap: var(--space-3);
  align-items: center;
  justify-content: space-between;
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
  gap: var(--space-1);
  min-width: 0;
  word-break: break-all;
}

.hint {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  align-items: center;
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.status {
  font-size: var(--text-sm);
  word-break: break-word;
}

.phase--watching {
  color: var(--ok);
  font-weight: 600;
}

.phase--left {
  color: var(--text-muted);
}

.back {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  align-items: center;
  padding: var(--space-2) var(--space-3);
  box-shadow: inset 0 0 0 1px var(--accent-bright);
}

.back span {
  margin-right: auto;
}

.warn {
  font-size: var(--text-sm);
  color: var(--danger);
}

.btn--ghost {
  padding: var(--space-1) var(--space-3);
  font-size: var(--text-sm);
}

.btn--tiny {
  padding: 0 var(--space-2);
}

.room {
  display: grid;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  box-shadow: inset 0 0 0 1px var(--border-strong);
}

.room__row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  align-items: center;
}

.seg {
  display: inline-flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}

.seg__btn {
  padding: var(--space-1) var(--space-3);
  font: inherit;
  font-size: var(--text-sm);
  color: var(--text);
  cursor: pointer;
  background: transparent;
  border: 0;
  box-shadow: inset 0 0 0 1px var(--border-strong);
}

.seg__btn--on {
  box-shadow: inset 0 0 0 2px var(--accent-bright);
}

.seg__btn:disabled {
  cursor: default;
  opacity: 0.6;
}

.toggle {
  display: inline-flex;
  gap: var(--space-2);
  align-items: center;
  cursor: pointer;
}

.offer {
  position: fixed;
  right: var(--space-4);
  bottom: var(--space-4);
  z-index: 60;
  width: min(380px, calc(100vw - 32px));
}

.offer__card {
  box-shadow: var(--glow);
}

.offer__inner {
  display: grid;
  gap: var(--space-2);
}

.offer__name {
  font-size: var(--text-lg);
  font-weight: 700;
  word-break: break-word;
}

.offer__actions {
  display: flex;
  gap: var(--space-3);
}
</style>
