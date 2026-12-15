// (v0.5.5) Mouse do PC controlando a tela do celular (src/composables/pointerMap.ts).
// Importa o TypeScript direto: precisa do Node 22.18+.
import test from "node:test";
import assert from "node:assert/strict";
import {
  containRect,
  KEEPALIVE_MS,
  MAX_SCROLL,
  MousePointer,
  normalize,
  parseCaps,
  pointerMessage,
  RELEASE_REPEATS,
  wheelDelta,
} from "../src/composables/pointerMap.ts";

const near = (a, b, eps = 1e-9) => assert.ok(Math.abs(a - b) < eps, `${a} ≉ ${b}`);

test("imagem larga numa janela alta: faixas pretas em cima e embaixo", () => {
  // Celular deitado 2400x1080 numa janela 1000x1000 -> imagem 1000x450 centralizada.
  const r = containRect(2400, 1080, { left: 0, top: 0, width: 1000, height: 1000 });
  near(r.width, 1000);
  near(r.height, 450);
  near(r.top, 275);
  near(r.left, 0);
});

test("imagem alta numa janela larga: faixas pretas nos lados, com a janela deslocada", () => {
  // Celular em pé 1080x2400 numa janela 1920x1080 que começa em (100, 50).
  const r = containRect(1080, 2400, { left: 100, top: 50, width: 1920, height: 1080 });
  near(r.height, 1080);
  near(r.width, 486);
  near(r.left, 100 + (1920 - 486) / 2);
  near(r.top, 50);
});

test("o centro da imagem é 0,5 / 0,5 e os cantos são 0 e 1, qualquer que seja a proporção", () => {
  for (const box of [
    { left: 0, top: 0, width: 1920, height: 1080 },
    { left: 30, top: 10, width: 800, height: 1200 },
    { left: 0, top: 0, width: 1000, height: 1000 },
  ]) {
    const r = containRect(2400, 1080, box);
    const c = normalize(r.left + r.width / 2, r.top + r.height / 2, box, 2400, 1080);
    near(c.x, 0.5);
    near(c.y, 0.5);
    const tl = normalize(r.left, r.top, box, 2400, 1080);
    const br = normalize(r.left + r.width, r.top + r.height, box, 2400, 1080);
    assert.deepEqual([tl.x, tl.y, br.x, br.y].map((v) => Math.round(v * 1e6) / 1e6), [0, 0, 1, 1]);
  }
});

test("clicar numa faixa preta não toca a tela, mas arrastar para fora segura o dedo na borda", () => {
  const box = { left: 0, top: 0, width: 1000, height: 1000 };
  assert.equal(normalize(500, 100, box, 2400, 1080), null, "faixa preta de cima");
  assert.equal(normalize(500, 900, box, 2400, 1080), null, "faixa preta de baixo");
  const held = normalize(500, 100, box, 2400, 1080, true);
  assert.deepEqual(held, { x: 0.5, y: 0 });
});

test("tamanho do vídeo desconhecido ou valores inválidos não geram posição", () => {
  const box = { left: 0, top: 0, width: 100, height: 100 };
  assert.equal(containRect(0, 0, box), null);
  assert.equal(normalize(50, 50, box, 0, 0), null);
  assert.equal(normalize(NaN, 50, box, 100, 100), null);
  assert.equal(containRect(100, 100, { left: 0, top: 0, width: 0, height: 100 }), null);
});

test("as mensagens seguem o contrato do touch.rs e cabem em 256 bytes", () => {
  const m = pointerMessage("down", { x: 0.123456789, y: 0.5 });
  assert.deepEqual(JSON.parse(m), { type: "pointer", action: "down", x: 0.1235, y: 0.5 });
  const s = pointerMessage("scroll", { x: 0.5, y: 0.5 }, 1, 0, { x: 0, y: -0.2 });
  assert.deepEqual(JSON.parse(s), { type: "pointer", action: "scroll", x: 0.5, y: 0.5, dx: 0, dy: -0.2 });
  assert.ok(new TextEncoder().encode(pointerMessage("move", { x: 0.99999, y: 0.99999 }, 0.5, 9)).length < 256);
  assert.equal(JSON.parse(pointerMessage("move", { x: 0, y: 0 }, 5)).pressure, 1, "pressão acima de 1 é limitada");
});

test("avisos do celular: só 'caps' com 'touch' booleano vale", () => {
  assert.deepEqual(parseCaps('{"type":"caps","touch":true}'), { touch: true });
  assert.deepEqual(parseCaps('{"type":"caps","touch":false}'), { touch: false });
  for (const bad of ['{"type":"caps","touch":"sim"}', '{"type":"other"}', "não é json", "", null, 5, new ArrayBuffer(2)]) {
    assert.equal(parseCaps(bad), null);
  }
  assert.equal(parseCaps("x".repeat(300)), null);
});

test("a roda do mouse vira um deslize: para baixo = dedo sobe, limitado", () => {
  assert.ok(wheelDelta(100) < 0, "roda para baixo: dedo sobe");
  assert.ok(wheelDelta(-100) > 0);
  assert.equal(wheelDelta(1e9), -MAX_SCROLL);
  assert.equal(wheelDelta(-1e9), MAX_SCROLL);
  assert.equal(wheelDelta(NaN), 0);
  assert.equal(wheelDelta(0), 0);
});

test("clique e arrasto: down, move, up repetido para não perder o 'soltar'", () => {
  const sent = [];
  const mouse = new MousePointer((t) => sent.push(JSON.parse(t)));
  mouse.move({ x: 0.1, y: 0.1 }, 0);
  assert.equal(sent.length, 0, "mover sem apertar não faz nada");
  mouse.down({ x: 0.2, y: 0.3 }, 0);
  mouse.down({ x: 0.9, y: 0.9 }, 1);
  assert.equal(sent.length, 1, "down duplicado é ignorado");
  mouse.move({ x: 0.4, y: 0.3 }, 20);
  mouse.up({ x: 0.4, y: 0.3 });
  assert.deepEqual(sent.map((m) => m.action), ["down", "move", ...Array(RELEASE_REPEATS).fill("up")]);
  assert.equal(mouse.isDown, false);
  mouse.up({ x: 0, y: 0 });
  assert.equal(sent.length, 2 + RELEASE_REPEATS, "soltar de novo não manda nada");
});

test("com o botão apertado e o mouse parado, a posição é reenviada para o celular não soltar o dedo", () => {
  const sent = [];
  const mouse = new MousePointer((t) => sent.push(JSON.parse(t)));
  mouse.down({ x: 0.5, y: 0.5 }, 0);
  mouse.keepAlive(KEEPALIVE_MS - 1);
  assert.equal(sent.length, 1);
  mouse.keepAlive(KEEPALIVE_MS);
  assert.deepEqual(sent[1], { type: "pointer", action: "move", x: 0.5, y: 0.5 });
  mouse.keepAlive(KEEPALIVE_MS + 10);
  assert.equal(sent.length, 2, "no máximo um reenvio por intervalo");
  mouse.cancel();
  assert.equal(sent.at(-1).action, "cancel");
  mouse.keepAlive(10_000);
  assert.equal(sent.length, 2 + RELEASE_REPEATS, "sem dedo na tela não reenvia");
});

test("cancelar sem dedo na tela não envia nada", () => {
  const sent = [];
  new MousePointer((t) => sent.push(t)).cancel();
  assert.equal(sent.length, 0);
});

test("a roda envia uma mensagem de rolagem na posição do mouse", () => {
  const sent = [];
  const mouse = new MousePointer((t) => sent.push(JSON.parse(t)));
  mouse.wheel({ x: 0.5, y: 0.7 }, 200);
  assert.equal(sent[0].action, "scroll");
  assert.ok(sent[0].dy < 0);
  assert.equal(sent[0].y, 0.7);
  mouse.wheel({ x: 0.5, y: 0.7 }, 0);
  assert.equal(sent.length, 1, "roda parada não rola");
});
