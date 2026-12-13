<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import type { InviteInfo, PeersSnapshot } from "../types";

const props = defineProps<{
  snapshot: PeersSnapshot | null;
  create: () => Promise<InviteInfo>;
  cancel: (hint: string) => Promise<void>;
  submitAnswer: (code: string) => Promise<void>;
}>();

const dialog = ref<HTMLDialogElement | null>(null);
const info = ref<InviteInfo | null>(null);
const error = ref<string | null>(null);
const notice = ref<string | null>(null);
const busy = ref(false);
const copied = ref(false);
const answer = ref("");
const now = ref(Date.now());
let clock: ReturnType<typeof setInterval> | undefined;

const qrSrc = computed(() =>
  info.value?.qrSvg ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.value.qrSvg)}` : "",
);
const remainingMs = computed(() => Math.max(0, (info.value?.expiresAt ?? 0) - now.value));
const expired = computed(() => info.value !== null && remainingMs.value === 0);
const remaining = computed(() => {
  const s = Math.ceil(remainingMs.value / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
});
/** O convite some da lista do backend quando é usado, cancelado ou expira. */
const stillActive = computed(
  () => info.value !== null && (props.snapshot?.invites.some((i) => i.hint === info.value?.hint) ?? false),
);
const used = computed(() => info.value !== null && !expired.value && props.snapshot !== null && !stillActive.value);

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

async function generate(): Promise<void> {
  busy.value = true;
  error.value = null;
  notice.value = null;
  answer.value = "";
  try {
    if (info.value && stillActive.value) await props.cancel(info.value.hint);
    info.value = await props.create();
  } catch (e) {
    info.value = null;
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

function open(): void {
  dialog.value?.showModal();
  now.value = Date.now();
  clock = setInterval(() => (now.value = Date.now()), 1000);
}

function onClose(): void {
  clearInterval(clock);
}

async function copy(): Promise<void> {
  if (!info.value) return;
  try {
    await navigator.clipboard.writeText(info.value.link);
    copied.value = true;
    setTimeout(() => (copied.value = false), 2000);
  } catch {
    error.value = "Não foi possível copiar. Selecione o link e copie à mão.";
  }
}

async function cancelInvite(): Promise<void> {
  if (!info.value) return;
  await props.cancel(info.value.hint);
  info.value = null;
}

async function sendAnswer(): Promise<void> {
  busy.value = true;
  error.value = null;
  notice.value = null;
  try {
    await props.submitAnswer(answer.value);
    answer.value = "";
    notice.value = "Código aceito. Conectando… o pedido do amigo vai aparecer na tela em instantes.";
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

onUnmounted(() => clearInterval(clock));
</script>

<template>
  <button class="btn" type="button" @click="open">
    <span aria-hidden="true">🤝</span>
    Convidar amigo
  </button>

  <dialog ref="dialog" class="dialog" aria-labelledby="invite-title" @close="onClose">
    <div class="panel">
      <div class="panel__inner invite">
        <header class="invite__header">
          <h2 id="invite-title">Convidar um amigo</h2>
          <button class="btn btn--ghost" type="button" aria-label="Fechar" @click="dialog?.close()">✕</button>
        </header>

        <p class="label">
          Envie o link ao seu amigo. Quando ele pedir para entrar, o Nick#ID dele aparece aqui no PC e você escolhe
          entre <strong>Aceitar</strong> e <strong>Recusar</strong>. Cada convite vale para uma entrada.
        </p>

        <p v-if="error" class="error" role="alert">{{ error }}</p>
        <p v-if="notice" class="notice" role="status">{{ notice }}</p>

        <div v-if="!info" class="invite__start">
          <button class="btn" type="button" :disabled="busy" @click="generate">
            {{ busy ? "Preparando…" : "Criar convite" }}
          </button>
          <p v-if="busy" class="label">Consultando a rede para a conexão pela Internet. Isso leva alguns segundos.</p>
        </div>

        <div v-else class="invite__body">
          <div v-if="info.qrSvg" class="qr" :class="{ 'qr--off': expired || used }">
            <img :src="qrSrc" alt="QR Code do convite" width="256" height="256" />
          </div>

          <div class="invite__side">
            <label class="label" for="invite-link">Link do convite</label>
            <textarea id="invite-link" class="link" readonly rows="4" :value="info.link" @focus="($event.target as HTMLTextAreaElement).select()" />
            <div class="row">
              <button class="btn" type="button" :disabled="expired || used" @click="copy">
                {{ copied ? "Copiado ✓" : "Copiar link" }}
              </button>
              <button class="btn btn--ghost" type="button" :disabled="busy" @click="generate">Novo convite</button>
              <button class="btn btn--ghost" type="button" @click="cancelInvite">Cancelar convite</button>
            </div>
            <p class="meta">
              <span v-if="expired">Convite expirado.</span>
              <span v-else-if="used">Convite já usado ou cancelado.</span>
              <span v-else>Válido por {{ remaining }}</span>
            </p>
            <p v-if="!info.qrSvg" class="meta">Não foi possível gerar o QR Code. Copie o link e envie por mensagem.</p>
            <!-- (v0.5.4) O QR Code sempre aparece; quando a oferta da Internet não cabe, ele vale na rede local. -->
            <p v-else-if="info.qrScope === 'lan' && info.internet" class="meta">
              O QR Code vale para quem está na mesma rede. Para conectar pela Internet, envie o link.
            </p>
          </div>

          <div class="net">
            <p class="label">Como o amigo vai conectar</p>
            <ul class="net__list">
              <li>
                <strong>Mesma rede (LAN Direta):</strong> automático. O app do amigo encontra este PC pela rede local.
              </li>
              <li v-if="info.internet">
                <strong>Outra rede (Internet P2P):</strong> o app do amigo vai gerar um <em>código de resposta</em>.
                Ele envia o código para você e você o cola abaixo.
                <span v-if="info.turn">Servidor TURN configurado.</span>
              </li>
              <li v-else>
                <strong>Outra rede:</strong> indisponível. Este PC não conseguiu falar com os servidores STUN, então o
                convite só funciona na mesma rede local.
              </li>
            </ul>

            <form v-if="info.internet" class="answer" @submit.prevent="sendAnswer">
              <label class="label" for="answer-code">Código de resposta do amigo</label>
              <div class="row">
                <input
                  id="answer-code"
                  v-model="answer"
                  class="input"
                  type="text"
                  autocomplete="off"
                  spellcheck="false"
                  placeholder="pta1a:…"
                />
                <button class="btn" type="submit" :disabled="busy || !answer.trim()">Conectar</button>
              </div>
            </form>
          </div>
        </div>
      </div>
    </div>
  </dialog>
</template>

<style scoped>
.dialog {
  width: min(760px, calc(100vw - 32px));
  padding: 0;
  color: var(--text);
  background: transparent;
  border: 0;
}

.dialog::backdrop {
  background: rgb(0 0 0 / 0.6);
}

.invite {
  display: grid;
  gap: var(--space-4);
}

.invite__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.invite__header h2 {
  font-size: var(--text-lg);
}

.invite__body {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: var(--space-4) var(--space-5);
  align-items: start;
}

.invite__body > .net {
  grid-column: 1 / -1;
}

.qr {
  padding: var(--space-2);
  background: #ffffff;
  line-height: 0;
}

.qr--off img {
  opacity: 0.08;
}

.invite__side {
  display: grid;
  gap: var(--space-2);
  min-width: 0;
}

.link,
.input {
  width: 100%;
  padding: var(--space-2);
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  color: var(--text);
  background: var(--surface-raised);
  border: 1px solid var(--border-strong);
  resize: none;
  word-break: break-all;
}

.row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.row .input {
  flex: 1;
  min-width: 200px;
}

.meta {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.net {
  display: grid;
  gap: var(--space-2);
}

.net__list {
  margin: 0;
  padding-left: var(--space-5);
  display: grid;
  gap: var(--space-2);
}

.answer {
  display: grid;
  gap: var(--space-2);
}

.error {
  color: var(--danger);
}

.notice {
  color: var(--ok);
}
</style>
