import { ref, watch, type Ref } from "vue";
import { clampOpacity, DEFAULT_PROFILE, profileById, type ProfileId } from "./remotePlay";

/**
 * (v0.5.3) Preferências do Remote Play, salvas no aparelho (localStorage): opacidade dos botões
 * virtuais, perfil de bitrate/latência e som ligado ou desligado. Um só estado para o app inteiro.
 * Nada aqui é sensível: são só preferências de tela.
 */
const KEYS = { opacity: "pta:remote.opacity", profile: "pta:remote.profile", audio: "pta:remote.audio" } as const;

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function persist<T>(r: Ref<T>, key: string, encode: (v: T) => string): void {
  watch(r, (v) => {
    try {
      localStorage.setItem(key, encode(v));
    } catch {
      /* sem persistência (modo privado): vale só nesta sessão */
    }
  });
}

const opacity = ref(clampOpacity(read(KEYS.opacity)));
const profile = ref<ProfileId>(profileById(read(KEYS.profile) ?? DEFAULT_PROFILE).id);
const audio = ref(read(KEYS.audio) !== "off");

persist(opacity, KEYS.opacity, (v) => String(clampOpacity(v)));
persist(profile, KEYS.profile, (v) => profileById(v).id);
persist(audio, KEYS.audio, (v) => (v ? "on" : "off"));

export function useRemotePlaySettings() {
  return { opacity, profile, audio };
}
