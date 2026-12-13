import { ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { LAYOUT_KEY, parseLayout, type PadLayout } from "./padLayout";
import { isMobile } from "./usePlatform";

/**
 * (v0.5.4) Layout do controle do app (XInput/Xbox ou D-Input/PlayStation), salvo no aparelho.
 *
 * Um estado só para a tela de controle e o Remote Play. No celular, a manete física lida pelo
 * código nativo vai direto do Rust para o PC; por isso a escolha também é avisada ao Rust
 * (`native_pad_layout`), que liga o mesmo bit nos pacotes dela.
 */
function load(): PadLayout {
  try {
    return parseLayout(localStorage.getItem(LAYOUT_KEY));
  } catch {
    return "xinput";
  }
}

const layout = ref<PadLayout>(load());

function syncNative(l: PadLayout): void {
  if (isMobile) void invoke("native_pad_layout", { dinput: l === "dinput" }).catch(() => {});
}

watch(layout, (l) => {
  try {
    localStorage.setItem(LAYOUT_KEY, l);
  } catch {
    /* armazenamento indisponível: vale só nesta sessão */
  }
  syncNative(l);
});
syncNative(layout.value);

export function usePadLayout() {
  const toggle = () => {
    layout.value = layout.value === "dinput" ? "xinput" : "dinput";
  };
  return { layout, toggle };
}
