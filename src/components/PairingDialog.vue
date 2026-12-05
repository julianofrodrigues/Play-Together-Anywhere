<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ControllersSnapshot, PairingInfo } from "../types";

const props = defineProps<{ snapshot: ControllersSnapshot | null }>();

const dialog = ref<HTMLDialogElement | null>(null);
const info = ref<PairingInfo | null>(null);
const error = ref<string | null>(null);
const busy = ref(false);
const now = ref(Date.now());
let clock: ReturnType<typeof setInterval> | undefined;

const qrSrc = computed(() =>
  info.value ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.value.qrSvg)}` : "",
);

/** O código pode ser trocado pelo backend após tentativas erradas; usa o valor ao vivo. */
const pin = computed(() => props.snapshot?.pairing?.pin ?? info.value?.pin ?? "");
const expiresAt = computed(() => props.snapshot?.pairing?.expiresAt ?? info.value?.expiresAt ?? 0);
const remainingMs = computed(() => Math.max(0, expiresAt.value - now.value));
const expired = computed(() => info.value !== null && remainingMs.value === 0);
const remaining = computed(() => {
  const s = Math.ceil(remainingMs.value / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
});
const connected = computed(() => props.snapshot?.slots.filter((s) => s.device).length ?? 0);
const manualAddress = computed(() => (info.value ? `http://${info.value.host}:${info.value.port}` : ""));

function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erro desconhecido.";
}

async function generate(host?: string): Promise<void> {
  busy.value = true;
  error.value = null;
  try {
    info.value = await invoke<PairingInfo>("pairing_start", { host: host ?? info.value?.host ?? null });
  } catch (e) {
    info.value = null;
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

async function open(): Promise<void> {
  dialog.value?.showModal();
  clock = setInterval(() => (now.value = Date.now()), 1000);
  await generate();
}

/** Fechar a janela encerra o pareamento: nenhum celular novo entra até abrir de novo. */
function onClose(): void {
  clearInterval(clock);
  info.value = null;
  void invoke("pairing_stop").catch(() => {});
}

function onHostChange(e: Event): void {
  void generate((e.target as HTMLSelectElement).value);
}

watch(expired, (isExpired) => {
  if (isExpired) void invoke("pairing_stop").catch(() => {});
});

onUnmounted(() => clearInterval(clock));
</script>

<template>
  <button class="btn connect-btn" type="button" @click="open">
    <span aria-hidden="true">📱</span>
    Conectar Controle Celular
  </button>

  <dialog ref="dialog" class="dialog" aria-labelledby="pair-title" @close="onClose">
    <div class="panel">
      <div class="panel__inner pair">
        <header class="pair__header">
          <h2 id="pair-title">Conectar celular como controle</h2>
          <button class="btn btn--ghost" type="button" aria-label="Fechar" @click="dialog?.close()">✕</button>
        </header>

        <p v-if="busy && !info" class="label" role="status">Gerando QR Code…</p>
        <p v-if="error" class="error" role="alert">{{ error }}</p>

        <div v-if="info" class="pair__body">
          <div class="qr" :class="{ 'qr--expired': expired }">
            <img :src="qrSrc" alt="QR Code para conectar o celular" width="256" height="256" />
            <div v-if="expired" class="qr__overlay">
              <p>QR Code expirado</p>
              <button class="btn" type="button" :disabled="busy" @click="generate()">Gerar novo</button>
            </div>
          </div>

          <ol class="steps">
            <li>Conecte o celular na <strong>mesma rede Wi-Fi</strong> deste PC.</li>
            <li>Abra a <strong>câmera</strong> do celular e aponte para o QR Code.</li>
            <li>Toque no link que aparecer e <strong>deite o celular</strong>.</li>
          </ol>

          <div class="manual">
            <p class="label">Sem câmera? Digite no navegador do celular</p>
            <code class="manual__url">{{ manualAddress }}</code>
            <p class="label">e use o código</p>
            <code class="manual__pin">{{ pin }}</code>
          </div>

          <div class="meta">
            <span v-if="!expired">Válido por {{ remaining }}</span>
            <span>{{ connected }} de 4 controles conectados</span>
            <label v-if="info.hosts.length > 1" class="meta__host">
              Rede
              <select :value="info.host" :disabled="busy" @change="onHostChange">
                <option v-for="h in info.hosts" :key="h" :value="h">{{ h }}</option>
              </select>
            </label>
          </div>
        </div>
      </div>
    </div>
  </dialog>
</template>

<style scoped>
.connect-btn {
  font-size: var(--text-md);
  padding: var(--space-3) var(--space-5);
}

.dialog {
  width: min(720px, calc(100vw - 32px));
  padding: 0;
  color: var(--text);
  background: transparent;
  border: 0;
}

.dialog::backdrop {
  background: rgb(0 0 0 / 0.6);
}

.pair__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-4);
}

.pair__header h2 {
  font-size: var(--text-lg);
}

.pair__body {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: var(--space-4) var(--space-5);
  align-items: start;
}

.qr {
  position: relative;
  grid-row: span 2;
  padding: var(--space-2);
  background: #ffffff;
  line-height: 0;
}

.qr--expired img {
  opacity: 0.08;
}

.qr__overlay {
  position: absolute;
  inset: 0;
  display: grid;
  place-content: center;
  gap: var(--space-3);
  line-height: normal;
  color: #182018;
  text-align: center;
}

.steps {
  margin: 0;
  padding-left: var(--space-5);
  display: grid;
  gap: var(--space-2);
}

.manual {
  display: grid;
  gap: var(--space-1);
}

.manual code {
  font-family: var(--font-mono);
}

.manual__url {
  word-break: break-all;
}

.manual__pin {
  font-size: var(--text-xl);
  letter-spacing: 0.3em;
  color: var(--accent-bright);
}

.meta {
  grid-column: 1 / -1;
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-4);
  align-items: center;
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.meta__host {
  display: flex;
  gap: var(--space-2);
  align-items: center;
}

select {
  font: inherit;
  color: var(--text);
  background: var(--surface-raised);
  border: 1px solid var(--border-strong);
}

.error {
  margin-bottom: var(--space-3);
  color: var(--danger);
}
</style>
