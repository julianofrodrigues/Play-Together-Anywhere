import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// Porta fixa: precisa coincidir com `devUrl` em src-tauri/tauri.conf.json.
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
