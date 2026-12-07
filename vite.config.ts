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
    // (v0.5.1) `tauri android dev` / `tauri ios dev` definem TAURI_DEV_HOST para o celular achar o Vite
    // na rede. No Desktop a variável não existe e o servidor continua só em localhost.
    host: process.env.TAURI_DEV_HOST || false,
    hmr: process.env.TAURI_DEV_HOST ? { protocol: "ws", host: process.env.TAURI_DEV_HOST, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
