/**
 * (v0.5.6) Reconhece o QR Code lido pelo scan do modo controle, antes de mandar ao Rust.
 *
 * O Rust (`src-tauri/src/pad_link.rs`, `parse_pairing_url`) é quem valida de verdade (formato,
 * token e endereço da rede local). Aqui só se separa o caso comum de ler o QR Code errado, para a
 * mensagem dizer o que fazer.
 */
import type { FriendStatus, PadLinkStatus } from "../types";

export type QrKind = "controller" | "invite" | "other";

/** Formato do QR Code do botão "Conectar Controle Celular" do PC: `http://<IPv4>:<porta>/?t=<hex>`. */
const CONTROLLER_QR = /^http:\/\/\d{1,3}(?:\.\d{1,3}){3}:\d{1,5}\/\?(?:[^#\s]*&)?t=[0-9a-f]{16,128}(?:&[^#\s]*)?$/i;

export function qrKind(text: unknown): QrKind {
  if (typeof text !== "string") return "other";
  const s = text.trim();
  if (s.length === 0 || s.length > 512) return "other";
  if (CONTROLLER_QR.test(s)) return "controller";
  // Convite de amigo (Nick#ID): esquema pta1: ou o link https de convite.
  if (/^pta1:/i.test(s) || /^https:\/\/[^/]+\/join\//i.test(s)) return "invite";
  return "other";
}

/** Mensagem para um QR Code que não é o do controle. */
export function wrongQrMessage(kind: QrKind): string {
  return kind === "invite"
    ? 'Este é um convite de amigo. Para jogar na sala de alguém, use "Entrar na sala de um amigo".'
    : 'Este QR Code não é o do controle. No PC, clique em "Conectar Controle Celular" e leia o QR Code que aparece.';
}

/** Fases em que há uma conexão aberta ou abrindo. */
export function padLinkActive(s: PadLinkStatus | null): boolean {
  return s?.phase === "connecting" || s?.phase === "connected" || s?.phase === "reconnecting";
}

/**
 * Status no formato que a tela de controle (`ControllerView`) já entende, para ela servir aos dois
 * modos (sala de um amigo e controle direto) sem mudar o comportamento da sala.
 */
export function asControllerStatus(s: PadLinkStatus): FriendStatus {
  return {
    phase: s.phase === "connected" || s.phase === "reconnecting" ? "connected" : "idle",
    route: "lan",
    host: s.host ? `PC ${s.host}` : null,
    slot: s.slot,
    message: s.message,
    answerCode: null,
    forcedDinput: s.forcedDinput,
    modeNotice: s.modeNotice,
  };
}
