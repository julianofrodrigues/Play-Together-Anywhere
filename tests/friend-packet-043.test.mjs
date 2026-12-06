// v0.4.3: correções do controle físico no PC que assiste (drift e P1 oscilando).
// Importa o TypeScript direto: precisa do Node 22.18+ (remoção de tipos habilitada por padrão).
import test from "node:test";
import assert from "node:assert/strict";
import { buildPacket } from "../src/composables/friendPacket.ts";
import { PadSlots } from "../src/composables/padSlots.ts";

const btn = (pressed, value = pressed ? 1 : 0) => ({ pressed, value });
const pad = (over = {}) => ({
  buttons: Array.from({ length: 17 }, () => btn(false)),
  axes: [0, 0, 0, 0],
  ...over,
});
const view = (p) => new DataView(p.buffer);

test("drift: analógico parado um pouco fora do centro nos dois eixos vira zero (zona morta radial)", () => {
  // Antes (0,1 por eixo) 0,12 passava como movimento. Agora o deslocamento total 0,13 fica abaixo de 0,15.
  const p = buildPacket(pad({ axes: [0.12, 0.07, -0.1, 0.1] }), 0);
  for (const at of [6, 8, 10, 12]) assert.equal(view(p).getInt16(at, true), 0);
});

test("fora da zona morta o valor é reescalado: começa perto de zero e chega ao máximo", () => {
  const near = view(buildPacket(pad({ axes: [0.2, 0, 0, 0] }), 0)).getInt16(6, true);
  assert.ok(near > 0 && near < 3000, `logo após a zona morta: ${near}`);
  assert.equal(view(buildPacket(pad({ axes: [1, 0, 0, 0] }), 0)).getInt16(6, true), 32767);
  assert.equal(view(buildPacket(pad({ axes: [0, -1, 0, 0] }), 0)).getInt16(8, true), 32767, "Y invertido");
});

test("gatilho solto que descansa em 3% conta como solto", () => {
  const buttons = Array.from({ length: 17 }, () => btn(false));
  buttons[6] = btn(false, 0.03);
  buttons[7] = btn(true, 0.5);
  const p = buildPacket(pad({ buttons }), 0);
  assert.equal(p[4], 0);
  assert.equal(p[5], 128);
});

test("P1 não oscila: o pacote neutro de uma manete física continua marcado como física", () => {
  assert.equal(buildPacket(null, 1)[1], 0, "sem manete nenhuma: sem a flag (comportamento antigo)");
  const p = buildPacket(null, 1, true);
  assert.equal(p[1], 1, "flag de manete física");
  assert.equal(view(p).getUint16(2, true), 0, "nenhum botão");
});

test("posições estáveis: manete que some por um instante volta para o mesmo P", () => {
  const s = new PadSlots(4);
  const a = { index: 0 };
  const b = { index: 1 };
  assert.deepEqual(s.assign([a, b]), [a, b, null, null]);
  // A some por um instante: B NÃO sobe para P1.
  assert.deepEqual(s.assign([b]), [null, b, null, null]);
  // A volta: P1 de novo.
  assert.deepEqual(s.assign([a, b]), [a, b, null, null]);
});

test("posições: manete nova pega a menor posição livre, sem tomar a reservada de quem sumiu", () => {
  const s = new PadSlots(4);
  const a = { index: 0 };
  const b = { index: 1 };
  const c = { index: 2 };
  s.assign([a, b]);
  // A sumiu e C chegou: C vai para P3, P1 continua reservado para A.
  assert.deepEqual(s.assign([b, c]), [null, b, c, null]);
  // Com 4 posições, uma 5ª manete fica de fora.
  const d = { index: 3 };
  const e = { index: 4 };
  const all = s.assign([a, b, c, d, e]);
  assert.deepEqual(all, [a, b, c, d]);
});
