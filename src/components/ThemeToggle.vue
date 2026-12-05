<script setup lang="ts">
import { computed } from "vue";
import { useTheme } from "../composables/useTheme";

const { theme, toggleTheme } = useTheme();

const isDark = computed(() => theme.value === "dark-redmagic");
const label = computed(() => (isDark.value ? "Tema: Escuro" : "Tema: Claro"));
</script>

<template>
  <button class="btn btn--ghost" type="button" :aria-label="`Alternar tema. ${label}`" @click="toggleTheme">
    <span aria-hidden="true">{{ isDark ? "🌙" : "☀️" }}</span>
    {{ isDark ? "Escuro" : "Claro" }}
  </button>
</template>
