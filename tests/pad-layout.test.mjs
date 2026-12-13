// (v0.5.4) Layout XInput / D-Input do controle do app (src/composables/padLayout.ts).
// Importa o TypeScript direto: precisa do Node 22.18+.
import test from "node:test";
import assert from "node:assert/strict";
import { buttonLabel, FLAG_DINPUT, layoutChip, parseLayout, withLayout } from "../src/composables/padLayout.ts";
import { encodeTouch, neutralLogical, BTN } from "../src/composables/touchPad.ts";

test("D-Input liga só o bit 1 das flags (FLAG_DINPUT do protocol.rs), sem mexer no resto", () => {
  assert.equal(FLAG_DINPUT, 0x02);
  const touch = encodeTouch({ ...neutralLogical(), buttons: BTN.A | BTN.HOME, rt: 1, lx: -1 }, 77);
  const ps = withLayout(touch, "dinput");
  assert.equal(ps[1], 0x02);
  assert.deepEqual([...ps.slice(2)], [...touch.slice(2)], "botões, eixos e sequência iguais");
  assert.equal(touch[1], 0, "não altera o pacote original");
  // Volta para XInput: o bit some e o resto continua.
  assert.deepEqual([...withLayout(ps, "xinput")], [...touch]);
});

test("a flag de manete física continua junto com o modo", () => {
  const physical = new Uint8Array(16);
  physical[0] = 1;
  physical[1] = 0x01;
  assert.equal(withLayout(physical, "dinput")[1], 0x03);
  assert.equal(withLayout(withLayout(physical, "dinput"), "xinput")[1], 0x01);
  assert.throws(() => withLayout(new Uint8Array(15), "dinput"));
});

test("valor salvo inválido volta para XInput; rótulos e botão iguais aos da página do controle", () => {
  for (const bad of [null, undefined, "", "DINPUT", "ps", 2, {}]) assert.equal(parseLayout(bad), "xinput", String(bad));
  assert.equal(parseLayout("dinput"), "dinput");
  assert.equal(buttonLabel("LT", "xinput"), "LT");
  assert.equal(buttonLabel("LT", "dinput"), "L2");
  assert.equal(buttonLabel("RB", "dinput"), "R1");
  assert.equal(layoutChip("xinput"), "🎮 XInput (Xbox)");
  assert.equal(layoutChip("dinput"), "🎮 D-Input (PS)");
});
