/**
 * (v0.5.2) Lógica do controle virtual de toque do app no celular, sem DOM nem Tauri, para ser
 * testada em Node (tests/touch-pad.test.mjs).
 *
 * É o mesmo comportamento da página do controle servida pelo PC (src-tauri/controller/controller.js):
 * D-Pad com 8 setores (diagonais), analógico com zona morta de 8% e reescala, e o pacote de 16 bytes
 * do protocolo (src-tauri/src/protocol.rs) sem a flag de manete física.
 */

/** Bits de botão: máscara do XInput, igual a `protocol::buttons`. */
export const BTN = {
  DPAD_UP: 0x0001,
  DPAD_DOWN: 0x0002,
  DPAD_LEFT: 0x0004,
  DPAD_RIGHT: 0x0008,
  START: 0x0010,
  SELECT: 0x0020,
  LS: 0x0040,
  RS: 0x0080,
  LB: 0x0100,
  RB: 0x0200,
  HOME: 0x0400,
  A: 0x1000,
  B: 0x2000,
  X: 0x4000,
  Y: 0x8000,
} as const;

export type ButtonName = keyof typeof BTN;

/** Estado lógico do controle. Analógicos de -1 a 1 com Y positivo = para cima; gatilhos de 0 a 1. */
export interface PadLogical {
  buttons: number;
  lt: number;
  rt: number;
  lx: number;
  ly: number;
  rx: number;
  ry: number;
}

export const neutralLogical = (): PadLogical => ({ buttons: 0, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 });

/** Zona morta do analógico de toque (fração do curso), igual à página do controle. */
export const TOUCH_STICK_DEADZONE = 0.08;
/** Abaixo disto (fração do raio) o dedo está no centro do D-Pad: nenhuma direção. */
export const DPAD_CENTER = 0.25;

const DPAD_SECTORS = [
  BTN.DPAD_RIGHT,
  BTN.DPAD_RIGHT | BTN.DPAD_DOWN,
  BTN.DPAD_DOWN,
  BTN.DPAD_DOWN | BTN.DPAD_LEFT,
  BTN.DPAD_LEFT,
  BTN.DPAD_LEFT | BTN.DPAD_UP,
  BTN.DPAD_UP,
  BTN.DPAD_UP | BTN.DPAD_RIGHT,
];

/**
 * Direções do D-Pad sob o dedo. `dx` e `dy` são a posição relativa ao centro, em frações do raio
 * (tela: Y positivo = para baixo). Diagonais apertam duas direções.
 */
export function dpadMask(dx: number, dy: number): number {
  if (!Number.isFinite(dx) || !Number.isFinite(dy) || Math.hypot(dx, dy) < DPAD_CENTER) return 0;
  const sector = (Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) + 8) % 8;
  return DPAD_SECTORS[sector];
}

/**
 * Vetor do analógico. `dx`/`dy` em pixels a partir do centro (tela: Y para baixo) e `travel` é o
 * curso máximo em pixels. Devolve x/y de -1 a 1 com Y positivo = para cima, e o deslocamento do
 * pino em pixels para desenhar.
 */
export function stickVector(dx: number, dy: number, travel: number) {
  const len = Math.hypot(dx, dy);
  if (!len || !Number.isFinite(len) || travel <= 0) return { x: 0, y: 0, px: 0, py: 0 };
  let mag = Math.min(len / travel, 1);
  mag = mag < TOUCH_STICK_DEADZONE ? 0 : (mag - TOUCH_STICK_DEADZONE) / (1 - TOUCH_STICK_DEADZONE);
  const ux = dx / len;
  const uy = dy / len;
  return { x: ux * mag, y: -uy * mag, px: ux * mag * travel, py: uy * mag * travel };
}

/** Algum botão ou gatilho passou de solto para apertado (resposta tátil). */
export function newlyPressed(before: PadLogical, after: PadLogical): boolean {
  return (after.buttons & ~before.buttons) !== 0 || (after.lt > 0 && before.lt === 0) || (after.rt > 0 && before.rt === 0);
}

const clamp = (v: number, lo: number, hi: number) => (Number.isFinite(v) ? Math.max(lo, Math.min(hi, v)) : 0);

/** Pacote de 16 bytes do controle de toque (flags 0 = "Toque" no PC do amigo). */
export function encodeTouch(l: PadLogical, seq: number): Uint8Array {
  const out = new Uint8Array(16);
  const v = new DataView(out.buffer);
  out[0] = 1; // versão do protocolo
  out[1] = 0;
  v.setUint16(2, l.buttons & 0xf7ff, true); // 0x0800 não existe no XInput
  out[4] = Math.round(clamp(l.lt, 0, 1) * 255);
  out[5] = Math.round(clamp(l.rt, 0, 1) * 255);
  v.setInt16(6, Math.round(clamp(l.lx, -1, 1) * 32767), true);
  v.setInt16(8, Math.round(clamp(l.ly, -1, 1) * 32767), true);
  v.setInt16(10, Math.round(clamp(l.rx, -1, 1) * 32767), true);
  v.setInt16(12, Math.round(clamp(l.ry, -1, 1) * 32767), true);
  v.setUint16(14, seq & 0xffff, true);
  return out;
}
