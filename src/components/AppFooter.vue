<script setup lang="ts">
/**
 * (v0.4.4) Rodapé com a assinatura do autor e a versão.
 * Fica embaixo de todas as telas (identidade, painel). O player de transmissão,
 * que ocupa a tela inteira, fica por cima dele.
 */
import { APP_VERSION, AUTHOR, BUILD_YEAR } from "../version";
</script>

<template>
  <footer class="footer">
    <span>Play Together Anywhere v{{ APP_VERSION }}</span>
    <span aria-hidden="true">·</span>
    <span>© {{ BUILD_YEAR }} {{ AUTHOR }}</span>
    <span aria-hidden="true">·</span>
    <!-- O projeto é open-source sob a licença MIT (package.json, Cargo.toml). -->
    <span>Licença MIT</span>
  </footer>
</template>

<style scoped>
.footer {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  justify-content: center;
  padding: var(--space-2) var(--space-4) var(--space-3);
  font-size: var(--text-sm);
  color: var(--text-muted);
  text-align: center;
}
</style>
