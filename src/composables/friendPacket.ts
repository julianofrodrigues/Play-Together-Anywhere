/**
 * Converte uma manete do navegador (Gamepad API, mapeamento "standard") no
 * pacote de 16 bytes do protocolo (ver src-tauri/src/protocol.rs). É a mesma
 * disposição usada pela página do celular, com flag de manete física.
 */

const FLAG_PHYSICAL = 0x01;
/** Deslocamento (0 a 1) abaixo do qual o analógico conta como parado. */
const STICK_DEADZONE = 0.15;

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

/**
 * (v0.4.3) Zona morta RADIAL de um analógico, com reescala.
 *
 * Antes cada eixo tinha uma zona morta quadrada de 0,1 sem reescala: um analógico
 * que "descansa" em 0,12 num eixo e 0,05 no outro mandava movimento fantasma
 * (drift) para o jogo do amigo. Agora olhamos o tamanho do deslocamento (x, y) como
 * um todo: abaixo de `STICK_DEADZONE` é zero; acima, o valor é reescalado para
 * começar do zero na borda da zona morta (sem "salto" ao sair dela). É o mesmo
 * tratamento do controle de celular (doc/controles.md).
 */
function stick(x: number | undefined, y: number | undefined): [number, number] {
  const fx = Number.isFinite(x) ? (x as number) : 0;
  const fy = Number.isFinite(y) ? (y as number) : 0;
  const mag = Math.hypot(fx, fy);
  if (mag < STICK_DEADZONE) return [0, 0];
  const k = (mag - STICK_DEADZONE) / (1 - STICK_DEADZONE) / mag;
  return [fx * k, fy * k];
}

/** Valor -1..1 para o inteiro de 16 bits do protocolo. */
function toInt16(v: number, invert: boolean): number {
  const scaled = Math.round(Math.max(-1, Math.min(1, v)) * 32767);
  return invert ? -scaled : scaled;
}

function trigger(b: { pressed: boolean; value: number } | undefined): number {
  if (!b) return 0;
  const v = Number.isFinite(b.value) ? Math.max(0, Math.min(1, b.value)) : b.pressed ? 1 : 0;
  // Gatilho solto às vezes descansa em 0,02 a 0,04; abaixo de 5% conta como solto (igual ao celular).
  return v < 0.05 ? 0 : Math.round(v * 255);
}

/**
 * `neutralPhysical`: se não houver manete (`pad` nulo), o pacote neutro ainda leva a
 * flag de manete física. Usado para "soltar tudo" de uma manete que sumiu por um
 * instante (janela sem foco, cabo USB), sem o PC do amigo achar que virou toque.
 */
export function buildPacket(pad: PadLike | null, seq: number, neutralPhysical = false): Uint8Array {
  const out = new Uint8Array(16);
  const view = new DataView(out.buffer);
  out[0] = 1; // versão do protocolo
  if (!pad && neutralPhysical) out[1] = FLAG_PHYSICAL;
  if (pad) {
    out[1] = FLAG_PHYSICAL;
    let mask = 0;
    for (const [index, bit] of Object.entries(BUTTON_BITS)) {
      if (pad.buttons[Number(index)]?.pressed) mask |= bit;
    }
    view.setUint16(2, mask, true);
    out[4] = trigger(pad.buttons[6]);
    out[5] = trigger(pad.buttons[7]);
    const [lx, ly] = stick(pad.axes[0], pad.axes[1]);
    const [rx, ry] = stick(pad.axes[2], pad.axes[3]);
    view.setInt16(6, toInt16(lx, false), true);
    view.setInt16(8, toInt16(ly, true), true); // no protocolo, positivo = para cima
    view.setInt16(10, toInt16(rx, false), true);
    view.setInt16(12, toInt16(ry, true), true);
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
