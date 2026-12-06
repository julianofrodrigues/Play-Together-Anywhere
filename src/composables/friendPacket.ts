/**
 * Converte uma manete do navegador (Gamepad API, mapeamento "standard") no
 * pacote de 16 bytes do protocolo (ver src-tauri/src/protocol.rs). É a mesma
 * disposição usada pela página do celular, com flag de manete física.
 */

const FLAG_PHYSICAL = 0x01;
const DEADZONE = 0.1;

/** Bit de cada botão no layout "standard" do navegador, na máscara do XInput. */
const BUTTON_BITS: Record<number, number> = {
  0: 0x1000, // A
  1: 0x2000, // B
  2: 0x4000, // X
  3: 0x8000, // Y
  4: 0x0100, // LB
  5: 0x0200, // RB
  8: 0x0020, // Select
  9: 0x0010, // Start
  10: 0x0040, // L3
  11: 0x0080, // R3
  12: 0x0001, // D-Pad cima
  13: 0x0002, // D-Pad baixo
  14: 0x0004, // D-Pad esquerda
  15: 0x0008, // D-Pad direita
  16: 0x0400, // Home
};

export interface PadLike {
  buttons: ReadonlyArray<{ pressed: boolean; value: number }>;
  axes: ReadonlyArray<number>;
}

function axis(v: number | undefined, invert: boolean): number {
  const n = Number.isFinite(v) ? (v as number) : 0;
  if (Math.abs(n) < DEADZONE) return 0;
  const clamped = Math.max(-1, Math.min(1, n));
  const scaled = Math.round(clamped * 32767);
  return invert ? -scaled : scaled;
}

function trigger(b: { pressed: boolean; value: number } | undefined): number {
  if (!b) return 0;
  const v = Number.isFinite(b.value) ? Math.max(0, Math.min(1, b.value)) : b.pressed ? 1 : 0;
  return Math.round(v * 255);
}

export function buildPacket(pad: PadLike | null, seq: number): Uint8Array {
  const out = new Uint8Array(16);
  const view = new DataView(out.buffer);
  out[0] = 1; // versão do protocolo
  if (pad) {
    out[1] = FLAG_PHYSICAL;
    let mask = 0;
    for (const [index, bit] of Object.entries(BUTTON_BITS)) {
      if (pad.buttons[Number(index)]?.pressed) mask |= bit;
    }
    view.setUint16(2, mask, true);
    out[4] = trigger(pad.buttons[6]);
    out[5] = trigger(pad.buttons[7]);
    view.setInt16(6, axis(pad.axes[0], false), true);
    view.setInt16(8, axis(pad.axes[1], true), true); // no protocolo, positivo = para cima
    view.setInt16(10, axis(pad.axes[2], false), true);
    view.setInt16(12, axis(pad.axes[3], true), true);
  }
  view.setUint16(14, seq & 0xffff, true);
  return out;
}

/** Duas leituras iguais (ignorando o número de sequência) não precisam ser reenviadas. */
export function samePacket(a: Uint8Array | null, b: Uint8Array): boolean {
  if (!a) return false;
  for (let i = 0; i < 14; i++) if (a[i] !== b[i]) return false;
  return true;
}
