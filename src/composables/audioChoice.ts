/**
 * (v0.6.0) De onde vem o som da transmissão. Funções sem efeito colateral (testadas em
 * tests/audio-choice.test.mjs). As regras dos nomes espelham `valid_exe` em
 * src-tauri/src/stream/audio_target.rs; o Rust confere de novo (a interface não é confiável).
 */
import type { AudioChoice } from "../types";

/** Escolhas da tela "Transmitir". */
export type AudioMode = "window" | "app" | "exclude" | "system";

export const MAX_EXCLUDED_APPS = 8;
export const MAX_EXE_LEN = 64;
export const DEFAULT_EXCLUDED_APPS = ["Discord.exe"];

/**
 * Apps de conversa que o Android pode tirar do som (`excludeUid`). Precisa ser a mesma lista do
 * `<queries>` do AndroidManifest do plugin pta-controller.
 */
export const CHAT_PACKAGES: { pkg: string; label: string }[] = [
  { pkg: "com.discord", label: "Discord" },
  { pkg: "com.whatsapp", label: "WhatsApp" },
  { pkg: "org.telegram.messenger", label: "Telegram" },
  { pkg: "com.skype.raider", label: "Skype" },
  { pkg: "us.zoom.videomeetings", label: "Zoom" },
  { pkg: "com.microsoft.teams", label: "Teams" },
];

const EXE_CHARS = /^[\p{L}\p{N} ._\-()+[\]&']+$/u;

/** Nome de executável aceito (`Discord.exe`), sem espaços nas pontas; `null` se não serve. */
export function validExe(name: string): string | null {
  const n = name.trim();
  const ok =
    n.length > 4 &&
    [...n].length <= MAX_EXE_LEN &&
    n.toLowerCase().endsWith(".exe") &&
    EXE_CHARS.test(n) &&
    !n.startsWith(".") &&
    !n.includes("..");
  return ok ? n : null;
}

/** Lê a lista digitada (vírgula, ponto e vírgula ou uma por linha). Repetidos e inválidos saem. */
export function parseAppList(text: string): { apps: string[]; invalid: string[] } {
  const apps: string[] = [];
  const invalid: string[] = [];
  for (const raw of text.split(/[,;\n]/)) {
    const t = raw.trim();
    if (!t) continue;
    const v = validExe(t);
    if (!v) invalid.push(t);
    else if (!apps.some((a) => a.toLowerCase() === v.toLowerCase())) apps.push(v);
  }
  return { apps: apps.slice(0, MAX_EXCLUDED_APPS), invalid };
}

/** Escolha inicial: só o som da janela, ou o PC inteiro sem os apps de conversa na tela inteira. */
export function defaultMode(isWindow: boolean, saved?: AudioMode | null): AudioMode {
  if (saved === "exclude" || saved === "system") return saved;
  if (isWindow && (saved === "window" || saved === "app")) return saved;
  return isWindow ? "window" : "exclude";
}

/** Monta o pedido para `stream_start`. `null` quando falta informação (app não escolhido etc.). */
export function buildChoice(mode: AudioMode, isWindow: boolean, app: string, excludedText: string): AudioChoice | null {
  switch (mode) {
    case "window":
      return isWindow ? { kind: "window" } : null;
    case "system":
      return { kind: "system" };
    case "app": {
      const exe = validExe(app);
      return exe ? { kind: "app", exe } : null;
    }
    case "exclude": {
      const { apps, invalid } = parseAppList(excludedText);
      return apps.length && !invalid.length ? { kind: "exclude", apps } : null;
    }
  }
}

export interface AudioPrefs {
  mode: AudioMode;
  excluded: string;
  /** Celular: tirar do som os apps de conversa. */
  mobileExclude: boolean;
}

const KEY = "pta.audio";

export function loadAudioPrefs(storage: Pick<Storage, "getItem"> | null): AudioPrefs {
  const fallback: AudioPrefs = { mode: "window", excluded: DEFAULT_EXCLUDED_APPS.join(", "), mobileExclude: true };
  try {
    const raw = storage?.getItem(KEY);
    if (!raw) return fallback;
    const p = JSON.parse(raw) as Partial<AudioPrefs>;
    const modes: AudioMode[] = ["window", "app", "exclude", "system"];
    return {
      mode: modes.includes(p.mode as AudioMode) ? (p.mode as AudioMode) : fallback.mode,
      excluded: typeof p.excluded === "string" ? p.excluded.slice(0, 600) : fallback.excluded,
      mobileExclude: typeof p.mobileExclude === "boolean" ? p.mobileExclude : true,
    };
  } catch {
    return fallback;
  }
}

export function saveAudioPrefs(storage: Pick<Storage, "setItem"> | null, prefs: AudioPrefs): void {
  try {
    storage?.setItem(KEY, JSON.stringify(prefs));
  } catch {
    /* sem armazenamento: só não lembra */
  }
}
