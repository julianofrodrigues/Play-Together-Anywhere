import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import pkg from "./package.json";

// Porta fixa: precisa coincidir com `devUrl` em src-tauri/tauri.conf.json.
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  // (v0.4.4) Versão e ano gravados no build, para o rodapé (src/version.ts).
  // A versão vem do package.json: o rodapé sempre mostra a versão do build.
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version),
    __BUILD_YEAR__: JSON.stringify(String(new Date().getFullYear())),
  },
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
