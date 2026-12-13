import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { LAYOUT_KEY, parseLayout, type PadLayout } from "./padLayout";
import { isMobile } from "./usePlatform";

/**
 * (v0.5.4) Layout do controle do app (XInput/Xbox ou D-Input/PlayStation), salvo no aparelho.
 *
 * Um estado só para a tela de controle e o Remote Play. No celular, a manete física lida pelo
 * código nativo vai direto do Rust para o PC; por isso a escolha também é avisada ao Rust
 * (`native_pad_layout`), que liga o mesmo bit nos pacotes dela.
 *
 * (v0.5.5) Dois valores: a **preferência** do usuário (salva) e o layout **em uso**. Quando o PC
 * do dono da sala não tem mais vaga no XInput do Windows, ele põe este aparelho em D-Input e
 * avisa (`forcedDinput` no status da sala, veja `useFriend.ts`). O layout em uso vira D-Input
 * na hora, sem gravar: ao sair da sala, ou quando abre vaga, volta à preferência.
 */
function load(): PadLayout {
  try {
    return parseLayout(localStorage.getItem(LAYOUT_KEY));
  } catch {
    return "xinput";
  }
}

function save(l: PadLayout): void {
  try {
    localStorage.setItem(LAYOUT_KEY, l);
  } catch {
    /* armazenamento indisponível: vale só nesta sessão */
  }
}

/** Escolha do usuário (botão do controle ou do menu do Remote Play). */
const preferred = ref<PadLayout>(load());
/** Layout em uso: a preferência, ou o D-Input decidido pelo PC (`applyHostLayout`). */
const current = ref<PadLayout>(preferred.value);

/** Escrever aqui (botão, `v-model`) é uma escolha do usuário: vale e fica salva. */
const layout = computed<PadLayout>({
  get: () => current.value,
  set: (l) => {
    preferred.value = l;
    current.value = l;
    save(l);
  },
});

function syncNative(l: PadLayout): void {
  if (isMobile) void invoke("native_pad_layout", { dinput: l === "dinput" }).catch(() => {});
}

watch(current, syncNative);
syncNative(current.value);

/**
 * (v0.5.5) Aviso de modo do PC: `"dinput"` = XInput cheio, abre direto em D-Input; `null` = sem
 * decisão do PC, volta à preferência do usuário. Nada é gravado.
 */
export function applyHostLayout(forced: PadLayout | null): void {
  current.value = forced ?? preferred.value;
}

export function usePadLayout() {
  const toggle = () => {
    layout.value = layout.value === "dinput" ? "xinput" : "dinput";
  };
  return { layout, toggle };
}
