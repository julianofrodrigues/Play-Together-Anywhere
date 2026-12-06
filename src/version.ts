/**
 * (v0.4.4) Versão e autoria do app, mostradas no rodapé (AppFooter.vue).
 *
 * A versão e o ano vêm do build (vite.config.ts lê o package.json). Para uma
 * versão nova, basta atualizar o número em package.json, src-tauri/Cargo.toml e
 * src-tauri/tauri.conf.json: o rodapé acompanha sozinho.
 */
export const APP_VERSION: string = __APP_VERSION__;
export const BUILD_YEAR: string = __BUILD_YEAR__;
export const AUTHOR = "Juliano Ferreira Rodrigues";
