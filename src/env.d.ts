/// <reference types="vite/client" />

/** Versão do app (de package.json), gravada no build pelo vite.config.ts. */
declare const __APP_VERSION__: string;
/** Ano do build, para o copyright do rodapé. */
declare const __BUILD_YEAR__: string;

declare module "*.vue" {
  import type { DefineComponent } from "vue";
  const component: DefineComponent<object, object, unknown>;
  export default component;
}
