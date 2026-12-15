<script setup lang="ts">
import { ref } from "vue";
import type { ControllerDevice, ControllersSnapshot } from "../types";
import ConnectionBadge from "./ConnectionBadge.vue";

defineProps<{ snapshot: ControllersSnapshot | null; error: string | null }>();
const emit = defineEmits<{ move: [id: string, slot: number]; disconnect: [id: string] }>();

const dragging = ref<string | null>(null);
const dropTarget = ref<number | null>(null);

function onDragStart(e: DragEvent, id: string): void {
  dragging.value = id;
  e.dataTransfer?.setData("text/plain", id);
  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
}

function onDrop(slot: number): void {
  if (dragging.value) emit("move", dragging.value, slot);
  dragging.value = null;
  dropTarget.value = null;
}

function modeTitle(mode: ControllerDevice["mode"]): string {
  return mode === "dinput"
    ? "O sistema vê este celular como um controle DualShock 4 (PlayStation)."
    : "O sistema vê este celular como um controle Xbox 360.";
}

function onSelect(id: string, e: Event): void {
  emit("move", id, Number((e.target as HTMLSelectElement).value));
}
</script>

<template>
  <section class="panel" aria-labelledby="slots-title">
    <div class="panel__inner">
      <div class="slots__header">
        <h2 id="slots-title" class="label">Jogadores</h2>
        <span class="hint">Arraste um controle para outro slot para trocar a ordem.</span>
      </div>

      <p v-if="snapshot?.backend === 'mock'" class="warn">
        Modo de desenvolvimento: este sistema não tem ViGEmBus, então os controles são simulados e os jogos não os
        enxergam.
      </p>
      <p v-if="error" class="warn" role="alert">{{ error }}</p>

      <ol class="slots">
        <li
          v-for="s in snapshot?.slots ?? []"
          :key="s.slot"
          class="slot"
          :class="{ 'slot--empty': !s.device, 'slot--drop': dropTarget === s.slot }"
          @dragover.prevent="dropTarget = s.slot"
          @dragleave="dropTarget = null"
          @drop.prevent="onDrop(s.slot)"
        >
          <span class="slot__num">P{{ s.slot }}</span>

          <div
            v-if="s.device"
            class="slot__device"
            draggable="true"
            @dragstart="onDragStart($event, s.device.id)"
            @dragend="dragging = null"
          >
            <p class="slot__name">{{ s.device.name }}</p>
            <p class="badges">
              <span class="badge" :class="{ 'badge--accent': s.device.method !== 'code' }">
                {{ s.device.method === "qr" ? "QR Code" : s.device.method === "friend" ? "Amigo (Nick#ID)" : "Código" }}
              </span>
              <ConnectionBadge v-if="s.device.method === 'friend'" :link="s.device.link" />
              <span class="badge">{{ s.device.source === "gamepad" ? "🎮 Manete física" : "👆 Toque" }}</span>
              <!-- (v0.5.5) Com o XInput cheio, `mode` já vem "dinput" (o modo real do controle). -->
              <span class="badge" :title="modeTitle(s.device.mode)">
                {{ s.device.mode === "dinput" ? "D-Input (PS4)" : "XInput (Xbox)" }}
              </span>
              <span v-if="s.device.xinputIndex !== null" class="badge">XInput {{ s.device.xinputIndex + 1 }}</span>
              <!-- (v0.5.4) Os comandos deste celular vão para a transmissão que este aparelho assiste. -->
              <span
                v-if="s.device.relayed"
                class="badge badge--accent"
                title="Este celular está jogando no PC que transmite para você. Volta para cá quando o player fecha ou é minimizado."
              >
                📺 Na transmissão
              </span>
            </p>
            <p v-if="s.device.padError" class="slot__error">{{ s.device.padError }}</p>
            <!-- (v0.5.5) XInput cheio: este jogador está como DualShock 4 (veja doc/controles.md). -->
            <p v-else-if="s.device.padNote" class="slot__note">⚠ {{ s.device.padNote }}</p>

            <div class="slot__actions">
              <label class="move">
                <span class="visually-hidden">Mover {{ s.device.name }} para</span>
                <select :value="s.slot" @change="onSelect(s.device.id, $event)">
                  <option v-for="n in 4" :key="n" :value="n">P{{ n }}</option>
                </select>
              </label>
              <button class="btn btn--ghost" type="button" @click="emit('disconnect', s.device.id)">
                Desconectar
              </button>
            </div>
          </div>

          <!-- (v0.5.5) Modo Hub do celular: o P1 é do próprio Host. -->
          <p v-else-if="s.slot === 1 && snapshot?.hostSlotReserved" class="slot__free">📱 Este celular (Host)</p>
          <p v-else class="slot__free">Livre</p>
        </li>
      </ol>
    </div>
  </section>
</template>

<style scoped>
.slots__header {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  align-items: baseline;
  justify-content: space-between;
}

.hint {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.warn {
  margin-top: var(--space-3);
  font-size: var(--text-sm);
  color: var(--danger);
}

.slots {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
  gap: var(--space-3);
  margin: var(--space-4) 0 0;
  padding: 0;
  list-style: none;
}

.slot {
  display: grid;
  gap: var(--space-2);
  align-content: start;
  min-height: 150px;
  padding: var(--space-3);
  background: var(--surface-raised);
  box-shadow: inset 0 0 0 1px var(--border);
  clip-path: var(--button-clip);
  border-radius: var(--radius);
}

.slot--empty {
  opacity: 0.7;
}

.slot--drop {
  box-shadow: inset 0 0 0 2px var(--accent-bright);
}

.slot__num {
  font-weight: 700;
  font-size: var(--text-lg);
  color: var(--accent-bright);
}

.slot__device {
  display: grid;
  gap: var(--space-2);
  cursor: grab;
}

.slot__name {
  font-weight: 600;
  word-break: break-word;
}

.badges {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}

.badge {
  padding: 1px var(--space-2);
  font-size: var(--text-sm);
  color: var(--text-muted);
  box-shadow: inset 0 0 0 1px var(--border);
}

.badge--accent {
  color: var(--accent-bright);
  box-shadow: inset 0 0 0 1px var(--border-strong);
}

.slot__error {
  font-size: var(--text-sm);
  color: var(--danger);
}

.slot__note {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.slot__actions {
  display: flex;
  gap: var(--space-2);
  align-items: center;
}

.slot__actions .btn {
  padding: var(--space-1) var(--space-3);
  font-size: var(--text-sm);
}

select {
  font: inherit;
  font-size: var(--text-sm);
  color: var(--text);
  background: var(--surface);
  border: 1px solid var(--border-strong);
}

.slot__free {
  color: var(--text-muted);
}

.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
}
</style>
