// Pacote de entrada do cliente de amigo (src/composables/friendPacket.ts).
// Importa o TypeScript direto: precisa do Node 22.18+ (remoção de tipos habilitada por padrão).
import test from "node:test";
import assert from "node:assert/strict";
import { buildPacket, samePacket } from "../src/composables/friendPacket.ts";

const btn = (pressed, value = pressed ? 1 : 0) => ({ pressed, value });
const pad = (over = {}) => ({
  buttons: Array.from({ length: 17 }, () => btn(false)),
  axes: [0, 0, 0, 0],
  ...over,
});
const view = (p) => new DataView(p.buffer);

test("sem manete: pacote neutro de 16 bytes, versão 1, sem flag de manete física", () => {
  const p = buildPacket(null, 5);
  assert.equal(p.length, 16);
  assert.equal(p[0], 1);
  assert.equal(p[1], 0);
  assert.equal(view(p).getUint16(2, true), 0);
  assert.equal(view(p).getUint16(14, true), 5);
});

test("botões do layout padrão viram a máscara do XInput", () => {
  const buttons = Array.from({ length: 17 }, () => btn(false));
  for (const i of [0, 1, 4, 9, 12, 16]) buttons[i] = btn(true);
  const p = buildPacket(pad({ buttons }), 0);
  // A 0x1000 | B 0x2000 | LB 0x0100 | Start 0x0010 | cima 0x0001 | Home 0x0400
  assert.equal(view(p).getUint16(2, true), 0x1000 | 0x2000 | 0x0100 | 0x0010 | 0x0001 | 0x0400);
  assert.equal(p[1], 1, "flag de manete física");
});

test("gatilhos analógicos e eixos, com Y invertido (positivo = para cima)", () => {
  const buttons = Array.from({ length: 17 }, () => btn(false));
  buttons[6] = btn(true, 0.5);
  buttons[7] = btn(true, 1);
  const p = buildPacket(pad({ buttons, axes: [1, 1, -1, -1] }), 0);
  assert.equal(p[4], 128);
  assert.equal(p[5], 255);
  const v = view(p);
  assert.equal(v.getInt16(6, true), 32767);
  assert.equal(v.getInt16(8, true), -32767);
  assert.equal(v.getInt16(10, true), -32767);
  assert.equal(v.getInt16(12, true), 32767);
});

test("zona morta e valores inválidos viram zero", () => {
  const p = buildPacket(pad({ axes: [0.05, -0.09, NaN, undefined] }), 0);
  const v = view(p);
  for (const at of [6, 8, 10, 12]) assert.equal(v.getInt16(at, true), 0);
});

test("duas leituras iguais não precisam ser reenviadas, mesmo com sequência diferente", () => {
  const a = buildPacket(pad(), 1);
  const b = buildPacket(pad(), 2);
  assert.equal(samePacket(a, b), true);
  assert.equal(samePacket(null, b), false);
  const buttons = Array.from({ length: 17 }, () => btn(false));
  buttons[0] = btn(true);
  assert.equal(samePacket(a, buildPacket(pad({ buttons }), 3)), false);
});
