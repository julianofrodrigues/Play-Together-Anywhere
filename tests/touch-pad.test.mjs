// Controle virtual de toque do app no celular (src/composables/touchPad.ts), v0.5.2.
// Importa o TypeScript direto: precisa do Node 22.18+.
import test from "node:test";
import assert from "node:assert/strict";
import { BTN, dpadMask, encodeTouch, neutralLogical, newlyPressed, stickVector } from "../src/composables/touchPad.ts";

const view = (p) => new DataView(p.buffer);

test("D-Pad: centro sem direção, 4 direções e diagonais", () => {
  assert.equal(dpadMask(0.1, 0.1), 0, "dedo no centro");
  assert.equal(dpadMask(0, -1), BTN.DPAD_UP);
  assert.equal(dpadMask(0, 1), BTN.DPAD_DOWN);
  assert.equal(dpadMask(-1, 0), BTN.DPAD_LEFT);
  assert.equal(dpadMask(1, 0), BTN.DPAD_RIGHT);
  assert.equal(dpadMask(0.7, -0.7), BTN.DPAD_UP | BTN.DPAD_RIGHT);
  assert.equal(dpadMask(-0.7, 0.7), BTN.DPAD_DOWN | BTN.DPAD_LEFT);
  assert.equal(dpadMask(NaN, 1), 0);
});

test("analógico: zona morta, fim de curso e Y para cima", () => {
  assert.deepEqual(stickVector(0, 0, 100), { x: 0, y: 0, px: 0, py: 0 });
  const small = stickVector(5, 0, 100);
  assert.equal(small.x, 0, "5% do curso fica na zona morta");
  const up = stickVector(0, -300, 100);
  assert.ok(Math.abs(up.y - 1) < 1e-9, "dedo acima do centro = Y positivo, limitado a 1");
  assert.ok(Math.abs(up.py + 100) < 1e-9, "o pino vai até o fim do curso");
  const right = stickVector(54, 0, 100);
  assert.ok(right.x > 0.49 && right.x < 0.51, `reescala após a zona morta: ${right.x}`);
});

test("resposta tátil só quando algo passa a ser apertado", () => {
  const a = { ...neutralLogical(), buttons: BTN.A };
  assert.equal(newlyPressed(neutralLogical(), a), true);
  assert.equal(newlyPressed(a, a), false, "segurar não vibra de novo");
  assert.equal(newlyPressed(a, neutralLogical()), false, "soltar não vibra");
  assert.equal(newlyPressed(neutralLogical(), { ...neutralLogical(), rt: 1 }), true, "gatilho");
  assert.equal(newlyPressed(neutralLogical(), { ...neutralLogical(), lx: 1 }), false, "analógico não vibra");
});

test("pacote do toque: 16 bytes, versão 1, sem flag de manete física", () => {
  const p = encodeTouch({ buttons: BTN.A | BTN.HOME | 0x0800, lt: 1, rt: 0.5, lx: -1, ly: 1, rx: 2, ry: NaN }, 70000);
  assert.equal(p.length, 16);
  assert.equal(p[0], 1);
  assert.equal(p[1], 0);
  assert.equal(view(p).getUint16(2, true), BTN.A | BTN.HOME, "bit 0x0800 descartado");
  assert.equal(p[4], 255);
  assert.equal(p[5], 128);
  assert.equal(view(p).getInt16(6, true), -32767);
  assert.equal(view(p).getInt16(8, true), 32767);
  assert.equal(view(p).getInt16(10, true), 32767, "valor fora da faixa é limitado");
  assert.equal(view(p).getInt16(12, true), 0, "NaN vira zero");
  assert.equal(view(p).getUint16(14, true), 70000 & 0xffff);
});
