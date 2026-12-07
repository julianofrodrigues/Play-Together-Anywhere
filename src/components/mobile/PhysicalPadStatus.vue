<script setup lang="ts">
import { computed } from "vue";

/** (v0.5.2) Manete física conectada ao celular: o controle virtual some e este cartão aparece. */
const props = defineProps<{
  name: string;
  slot: number | null;
  connection?: "usb" | "bluetooth" | null;
  battery?: { level: number; charging: boolean } | null;
  /** Leitura pela Gamepad API da WebView (sem a ponte nativa). */
  fallback?: boolean;
}>();

const connectionLabel = computed(() =>
  props.connection === "usb" ? "Cabo USB-C / OTG" : props.connection === "bluetooth" ? "Bluetooth" : "Conectada",
);
const batteryLabel = computed(() => {
  const b = props.battery;
  if (!b) return "Não informada pela manete";
  return `${b.level}%${b.charging ? " · carregando" : ""}`;
});
</script>

<template>
  <section class="panel phys" aria-labelledby="phys-title" role="status">
    <div class="panel__inner phys__inner">
      <p class="label" id="phys-title">Manete física conectada</p>
      <p class="phys__name">🎮 {{ name }}</p>
      <dl class="phys__facts">
        <div>
          <dt class="label">Jogador</dt>
          <dd class="phys__slot">{{ slot ? `P${slot}` : "—" }}</dd>
        </div>
        <div>
          <dt class="label">Conexão</dt>
          <dd>{{ connectionLabel }}</dd>
        </div>
        <div>
          <dt class="label">Bateria</dt>
          <dd>{{ batteryLabel }}</dd>
        </div>
      </dl>
      <p class="phys__hint">
        Todos os comandos vêm da manete. Se ela desconectar, os botões da tela voltam na hora, no mesmo slot.
      </p>
      <p v-if="fallback" class="phys__hint">
        Leitura pelo navegador interno: aperte um botão da manete se ela não responder.
      </p>
    </div>
  </section>
</template>

<style scoped>
.phys {
  width: min(520px, calc(100vw - 32px));
}

.phys__inner {
  display: grid;
  gap: var(--space-3);
}

.phys__name {
  font-size: var(--text-lg);
  font-weight: 700;
  word-break: break-word;
}

.phys__facts {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--space-3);
  margin: 0;
}

.phys__facts dd {
  margin: var(--space-1) 0 0;
  font-weight: 600;
}

.phys__slot {
  font-size: var(--text-xl);
  color: var(--accent-bright);
}

.phys__hint {
  font-size: var(--text-sm);
  color: var(--text-muted);
}
</style>
