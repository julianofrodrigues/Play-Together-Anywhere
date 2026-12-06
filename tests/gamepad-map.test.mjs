// Testes de unidade da normalização de manetes (src-tauri/controller/gamepad-map.js).
// O arquivo é um script comum de navegador; aqui ele roda num contexto isolado do Node.
//
// Uso:  npm run test:controller

import { test, describe } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SOURCE = fs.readFileSync(path.join(ROOT, "src-tauri/controller/gamepad-map.js"), "utf8");

function load() {
  const sandbox = {};
  sandbox.globalThis = sandbox;
  vm.runInNewContext(SOURCE, sandbox, { filename: "gamepad-map.js" });
  return sandbox.PtaGamepad;
}
const G = load();
/** Objetos do outro contexto têm outro Object.prototype; compara só os dados. */
const plain = (x) => (x === null || x === undefined ? x : JSON.parse(JSON.stringify(x)));

// ---------------------------------------------------------------------------
// Manetes falsas
// ---------------------------------------------------------------------------

/** Manete com `nButtons` botões e `nAxes` eixos, tudo solto. */
function pad({ id = "Manete de teste", mapping = "standard", nButtons = 17, nAxes = 4, axes } = {}) {
  return {
    id,
    mapping,
    connected: true,
    buttons: Array.from({ length: nButtons }, () => ({ pressed: false, value: 0 })),
    axes: axes ? [...axes] : Array.from({ length: nAxes }, () => 0),
  };
}
const press = (gp, ...idx) => {
  for (const i of idx) gp.buttons[i] = { pressed: true, value: 1 };
  return gp;
};
const pressedNames = (state) => Object.keys(state.buttons).filter((k) => state.buttons[k]).sort();
const readOnce = (gp, profile) => G.createReader(profile ?? G.chooseProfile(gp, null).profile).read(gp);

// ---------------------------------------------------------------------------

describe("perfil padrão (W3C)", () => {
  test("cada índice standard vira o botão da tela na mesma posição", () => {
    const expected = {
      0: "A", 1: "B", 2: "X", 3: "Y", 4: "LB", 5: "RB", 8: "SELECT", 9: "START", 10: "LS", 11: "RS",
      12: "DPAD_UP", 13: "DPAD_DOWN", 14: "DPAD_LEFT", 15: "DPAD_RIGHT", 16: "HOME",
    };
    for (const [i, name] of Object.entries(expected)) {
      assert.deepEqual(pressedNames(readOnce(press(pad(), Number(i)))), [name], `índice ${i}`);
    }
  });

  test("gatilhos analógicos nos botões 6 e 7", () => {
    const gp = pad();
    gp.buttons[6] = { pressed: true, value: 0.4 };
    gp.buttons[7] = { pressed: true, value: 1 };
    const s = readOnce(gp);
    assert.equal(s.LT, 0.4);
    assert.equal(s.RT, 1);
    assert.deepEqual(pressedNames(s), []);
  });

  test("analógicos: Y invertido (cima = positivo) e zona morta", () => {
    const s = readOnce(pad({ axes: [1, -1, 0.05, 0.05] }));
    assert.ok(s.LX > 0.6 && s.LY > 0.6, JSON.stringify(s));
    assert.deepEqual([s.RX, s.RY], [0, 0], "ruído dentro da zona morta é zero");
  });

  test("lista os nomes lógicos iguais aos do protocolo", () => {
    assert.deepEqual([...G.LOGICAL_BUTTONS].sort(), [
      "A", "B", "DPAD_DOWN", "DPAD_LEFT", "DPAD_RIGHT", "DPAD_UP", "HOME", "LB", "LS", "RB", "RS", "SELECT", "START", "X", "Y",
    ]);
  });
});

describe("escolha do perfil", () => {
  test("standard, Ace Pocket pelo nome, genéricos pelo número de botões", () => {
    assert.equal(G.chooseProfile(pad(), null).profile.id, "standard");
    assert.equal(G.chooseProfile(pad({ id: "AceGamer Pocket Controller" }), null).profile.id, "switch-layout");
    assert.equal(G.chooseProfile(pad({ id: "Ace Pocket (Vendor: 2dc8)" }), null).source, "detectado");
    assert.equal(G.chooseProfile(pad({ mapping: "", nButtons: 15 }), null).profile.id, "android-hid");
    assert.equal(G.chooseProfile(pad({ mapping: "", nButtons: 12 }), null).profile.id, "dinput");
  });

  test("escolha salva vence a detecção; 'auto' volta para a detecção", () => {
    const saved = G.parseSaved(JSON.stringify([["AceGamer Pocket Controller", { selected: "standard" }]]));
    assert.equal(G.chooseProfile(pad({ id: "AceGamer Pocket Controller" }), saved).profile.id, "standard");
    const custom = { id: "custom", name: "x", buttons: { A: [{ b: 5 }] }, triggers: {}, sticks: {} };
    const auto = G.parseSaved(JSON.stringify([["AceGamer Pocket Controller", { selected: "auto", custom }]]));
    assert.equal(G.chooseProfile(pad({ id: "AceGamer Pocket Controller" }), auto).profile.id, "switch-layout");
  });
});

describe("perfis não padrão", () => {
  test("layout Switch (Ace Pocket): A↔B e X↔Y trocados para a posição bater com a tela", () => {
    const p = G.BUILTIN_BY_ID["switch-layout"];
    assert.deepEqual(pressedNames(readOnce(press(pad(), 0), p)), ["B"]);
    assert.deepEqual(pressedNames(readOnce(press(pad(), 1), p)), ["A"]);
    assert.deepEqual(pressedNames(readOnce(press(pad(), 2), p)), ["Y"]);
    assert.deepEqual(pressedNames(readOnce(press(pad(), 3), p)), ["X"]);
    assert.deepEqual(pressedNames(readOnce(press(pad(), 4), p)), ["LB"], "o resto continua igual");
  });

  test("HID genérico: ordem Linux/Android e D-Pad em eixos", () => {
    const p = G.BUILTIN_BY_ID["android-hid"];
    const gp = pad({ mapping: "", nButtons: 15, nAxes: 8 });
    const reader = G.createReader(p);
    reader.read(gp); // vê os eixos em repouso
    press(gp, 3, 6, 12);
    gp.axes[6] = -1; // D-Pad esquerda
    assert.deepEqual(pressedNames(reader.read(gp)), ["DPAD_LEFT", "HOME", "LB", "X"]);
  });

  test("DirectInput: □ ✕ ○ △ em 0–3 e D-Pad no chapéu do eixo 9", () => {
    const p = G.BUILTIN_BY_ID.dinput;
    const gp = pad({ mapping: "", nButtons: 13, nAxes: 10 });
    gp.axes[9] = 9 / 7; // chapéu solto
    press(gp, 1);
    assert.deepEqual(pressedNames(readOnce(gp, p)), ["A"]);
    gp.axes[9] = -1 + 2 / 7; // cima + direita
    assert.deepEqual(pressedNames(readOnce(pad({ nAxes: 10, axes: gp.axes }), p)), ["DPAD_RIGHT", "DPAD_UP"]);
  });

  test("decodeHat: 8 direções e repouso", () => {
    const dirs = [["up"], ["right", "up"], ["right"], ["down", "right"], ["down"], ["down", "left"], ["left"], ["left", "up"]];
    dirs.forEach((d, k) => assert.deepEqual(Object.keys(G.decodeHat(-1 + (2 / 7) * k)).sort(), d, `k=${k}`));
    assert.equal(G.decodeHat(9 / 7), null);
    assert.equal(G.decodeHat(NaN), null);
  });
});

describe("gatilhos e D-Pad em eixos (sem disparo fantasma)", () => {
  const axisTrigger = { id: "t", name: "t", buttons: { DPAD_LEFT: [{ a: 1, dir: -1, rest: 0 }] }, triggers: { LT: [{ a: 0, dir: 1, rest: -1 }] }, sticks: {} };

  test("gatilho em eixo que o navegador reporta 0 antes do primeiro movimento não dispara", () => {
    const reader = G.createReader(G.validateProfile(axisTrigger));
    const gp = pad({ axes: [0, 0] }); // 0 = meio curso se o repouso é -1
    assert.equal(reader.read(gp).LT, 0, "fantasma de 0,5 bloqueado");
    gp.axes[0] = -1; // agora visto em repouso
    assert.equal(reader.read(gp).LT, 0);
    gp.axes[0] = 0;
    assert.equal(reader.read(gp).LT, 0.5);
    gp.axes[0] = 1;
    assert.equal(reader.read(gp).LT, 1);
  });

  test("eixo de gatilho (repousa em -1) usado como D-Pad nunca fica apertado", () => {
    const reader = G.createReader(G.validateProfile(axisTrigger));
    const gp = pad({ axes: [0, -1] });
    for (let i = 0; i < 5; i++) assert.deepEqual(pressedNames(reader.read(gp)), []);
  });

  test("histerese: botão em eixo não 'treme' perto do limite", () => {
    const reader = G.createReader(G.validateProfile(axisTrigger));
    const gp = pad({ axes: [-1, 0] });
    reader.read(gp);
    const seq = [-0.55, -0.45, -0.52, -0.35, -0.31, -0.29, -0.4, -0.49].map((v) => {
      gp.axes[1] = v;
      return reader.read(gp).buttons.DPAD_LEFT ? 1 : 0;
    });
    assert.deepEqual(seq, [1, 1, 1, 1, 1, 0, 0, 0]);
  });
});

describe("segurança: entradas da Gamepad API saneadas", () => {
  test("NaN, Infinity, tipos errados e listas curtas viram zero", () => {
    const gp = {
      id: "x", mapping: "standard",
      buttons: [{ pressed: "sim", value: NaN }, { value: Infinity }, null, 7, { value: "0.9" }],
      axes: [NaN, Infinity, -Infinity, "1"],
    };
    const s = readOnce(gp);
    assert.deepEqual(pressedNames(s), ["Y"], "só números finitos contam (7 satura em 1); NaN, Infinity e texto não apertam");
    for (const k of ["LT", "RT", "LX", "LY", "RX", "RY"]) assert.ok(Number.isFinite(s[k]) && Math.abs(s[k]) <= 1, k);
    assert.doesNotThrow(() => readOnce({ id: 1, mapping: null, buttons: null, axes: undefined }));
    assert.doesNotThrow(() => readOnce({}));
  });

  test("perfil com índices inválidos, campos estranhos ou tipos errados é limpo", () => {
    const p = G.validateProfile({
      id: "x", name: "<b>oi</b>\u0000",
      buttons: { A: [{ b: 999 }], B: [{ b: -1 }], X: [{ b: 1.5 }], Y: [{ b: 3, evil: 1 }], LB: "x", __proto__: { HOME: [{ b: 0 }] }, NOPE: [{ b: 1 }] },
      triggers: { LT: [{ a: 99, dir: 1 }], RT: [{ a: 2, dir: 2 }] },
      sticks: { LX: { a: 3, inv: "yes" }, LY: { a: -3 } },
      extra: () => 1,
    });
    assert.deepEqual(Object.keys(p.buttons), ["Y"]);
    assert.deepEqual(plain(p.buttons.Y), [{ b: 3 }]);
    assert.deepEqual(plain(p.triggers), {});
    assert.deepEqual(plain(p.sticks), { LX: { a: 3, inv: false } });
    assert.equal(p.name, "<b>oi</b>", "texto limpo de controle; o HTML é inofensivo porque só vai para textContent");
    assert.equal("extra" in p, false);
    assert.equal(G.validateProfile({ buttons: { A: [{ b: 100 }] } }), null, "nada válido sobrou");
    assert.equal(G.validateProfile([1, 2]), null);
  });

  test("no máximo 3 vínculos por controle", () => {
    const p = G.validateProfile({ buttons: { A: [0, 1, 2, 3, 4].map((b) => ({ b })) } });
    assert.equal(p.buttons.A.length, 3);
  });

  test("armazenamento adulterado: JSON inválido, gigante, __proto__ e tipos errados", () => {
    assert.equal(G.parseSaved("{").size, 0);
    assert.equal(G.parseSaved("x".repeat(20000)).size, 0);
    assert.equal(G.parseSaved(null).size, 0);
    const evil = JSON.stringify([
      ["__proto__", { selected: "standard" }],
      ["ok", { selected: "standard" }],
      ["bad", { selected: "nao-existe" }],
      ["bad2", { selected: "custom" }],
      ["bad3", { selected: "toString" }],
      [42, { selected: "standard" }],
      "lixo",
    ]);
    const m = G.parseSaved(evil);
    assert.deepEqual([...m.keys()].sort(), ["__proto__", "ok"]);
    assert.equal({}.selected, undefined, "Object.prototype não foi alterado");
    assert.equal(G.chooseProfile(pad({ id: "__proto__" }), m).profile.id, "standard");
  });

  test("guarda no máximo 8 manetes (as mais recentes)", () => {
    const entries = Array.from({ length: 12 }, (_, i) => [`pad${i}`, { selected: "standard" }]);
    const m = G.parseSaved(JSON.stringify(entries));
    assert.equal(m.size, G.MAX_SAVED_PROFILES);
    assert.ok(m.has("pad11") && !m.has("pad0"));
    assert.equal(G.parseSaved(G.serializeSaved(m)).size, G.MAX_SAVED_PROFILES);
  });

  test("gamepad.id: sem caracteres de controle e com tamanho limitado", () => {
    assert.equal(G.sanitizeId("Pad\u0000\u001b[31m"), "Pad[31m");
    assert.equal(G.sanitizeId("x".repeat(500)).length, 128);
    assert.equal(G.sanitizeId(undefined), "desconhecido");
  });

  test("perfis embutidos são imutáveis", () => {
    const p = G.BUILTIN_BY_ID.standard;
    assert.throws(() => {
      "use strict";
      p.buttons.A = [{ b: 9 }];
    });
    assert.equal(p.buttons.A[0].b, 0);
  });
});

/**
 * Simula a captura da calibração: `frames` é uma lista de estados da manete
 * (cada um repetido `hold` leituras, como um dedo real). Devolve os vínculos
 * capturados, na ordem.
 */
function runCapture(initial, frames, kind = "button", hold = 6, base = G.baselineFrom(G.snapshot(initial))) {
  const cap = G.createCapture(base);
  const out = [];
  let rejected = 0;
  for (const f of frames) {
    for (let k = 0; k < hold; k++) {
      const r = cap.feed(G.snapshot(typeof f === "function" ? f(k) : f), kind);
      if (r.binding) out.push(plain(r.binding));
      if (r.rejected) rejected += 1;
    }
  }
  return { bindings: out, rest: plain(cap.rest()), noisy: plain(cap.noisy()), rejected };
}
const withAxes = (axes, opts = {}) => pad({ nButtons: 8, ...opts, axes });
const withButton = (i, b, nAxes = 4) => {
  const gp = pad({ nButtons: 8, nAxes });
  gp.buttons[i] = b;
  return gp;
};
const idle = (nAxes = 4) => pad({ nButtons: 8, nAxes });

describe("calibração: gatilhos L2/R2 (ZL/ZR) em buttons[] e em axes[]", () => {
  test("gatilho em buttons[]: com pressed, com touched, ou com valor acima de 0,15", () => {
    assert.deepEqual(runCapture(idle(), [idle(), withButton(6, { pressed: true, value: 0 }), idle()]).bindings, [{ b: 6 }]);
    assert.deepEqual(runCapture(idle(), [idle(), withButton(6, { pressed: false, touched: true, value: 0 }), idle()]).bindings, [{ b: 6 }]);
    assert.deepEqual(runCapture(idle(), [idle(), withButton(7, { pressed: false, value: 0.2 }), idle()]).bindings, [{ b: 7 }]);
    assert.deepEqual(runCapture(idle(), [idle(), withButton(7, { pressed: false, value: 0.1 }), idle()]).bindings, [], "abaixo do limiar");
  });

  test("gatilho em eixo com repouso -1 (vai de -1 a 1)", () => {
    const r = runCapture(withAxes([0, 0, 0, 0, -1]), [withAxes([0, 0, 0, 0, -1]), withAxes([0, 0, 0, 0, 1]), withAxes([0, 0, 0, 0, -1])]);
    assert.deepEqual(r.bindings, [{ a: 4, dir: 1, rest: -1 }]);
  });

  test("gatilho em eixo com repouso +1 (vai de 1 a -1)", () => {
    const r = runCapture(withAxes([0, 0, 0, 0, 1]), [withAxes([0, 0, 0, 0, 1]), withAxes([0, 0, 0, 0, -1]), withAxes([0, 0, 0, 0, 1])]);
    assert.deepEqual(r.bindings, [{ a: 4, dir: -1, rest: -1 }], "repouso -1 no sentido do aperto");
  });

  test("gatilho em eixo com repouso 0 (meio eixo, vai de 0 a 1)", () => {
    const r = runCapture(withAxes([0, 0, 0, 0, 0]), [withAxes([0, 0, 0, 0, 0]), withAxes([0, 0, 0, 0, 1]), withAxes([0, 0, 0, 0, 0])]);
    assert.deepEqual(r.bindings, [{ a: 4, dir: 1, rest: 0 }]);
  });

  test("Chrome reporta 0 até o 1º movimento: o repouso real (-1) vem da soltura", () => {
    // Começa em 0 (sentinela), aperta (1), solta e para em -1, o repouso de verdade.
    const r = runCapture(withAxes([0, 0, 0, 0, 0]), [withAxes([0, 0, 0, 0, 0]), withAxes([0, 0, 0, 0, 1]), withAxes([0, 0, 0, 0, -1])]);
    assert.deepEqual(r.bindings, [{ a: 4, dir: 1, rest: -1 }]);
    assert.equal(r.rest[4], -1, "zero dinâmico atualizado");
  });

  test("eixo que 'acorda' de 0 para -1 sozinho vira repouso, não aperto fantasma", () => {
    const woke = withAxes([0, 0, 0, 0, -1]);
    const r = runCapture(withAxes([0, 0, 0, 0, 0]), [woke], "button", 30);
    assert.deepEqual(r.bindings, [], "nada capturado");
    assert.equal(r.rest[4], -1);
    // Depois de adotado, o aperto real é reconhecido normalmente.
    const cap = G.createCapture(G.baselineFrom(G.snapshot(withAxes([0, 0, 0, 0, 0]))));
    for (let k = 0; k < 30; k++) cap.feed(G.snapshot(woke), "button");
    const got = [];
    for (const f of [withAxes([0, 0, 0, 0, 1]), woke]) for (let k = 0; k < 6; k++) { const x = cap.feed(G.snapshot(f), "button"); if (x.binding) got.push(plain(x.binding)); }
    assert.deepEqual(got, [{ a: 4, dir: 1, rest: -1 }]);
  });

  test("só aceita depois de soltar; segurar não captura", () => {
    const r = runCapture(idle(), [idle(), withButton(6, { pressed: true, value: 1 })], "button", 40);
    assert.deepEqual(r.bindings, []);
  });

  test("gatilho que vem em buttons[] e axes[] ao mesmo tempo: o botão tem preferência", () => {
    const both = withAxes([0, 0, 0, 0, 1]);
    both.buttons[6] = { pressed: true, value: 1 };
    const r = runCapture(withAxes([0, 0, 0, 0, -1]), [withAxes([0, 0, 0, 0, -1]), both, withAxes([0, 0, 0, 0, -1])]);
    assert.deepEqual(r.bindings, [{ b: 6 }]);
  });

  test("leve oscilação de analógico (zona morta) não conta como aperto", () => {
    const r = runCapture(idle(), [withAxes([0.3, -0.3, 0.2, 0.1]), idle()]);
    assert.deepEqual(r.bindings, []);
  });

  test("toque leve num analógico (0,3) durante um passo é recusado, sem virar vínculo", () => {
    const r = runCapture(idle(), [idle(), withAxes([0.3, 0, 0, 0]), idle()]);
    assert.deepEqual(r.bindings, []);
    assert.ok(r.rejected >= 1, "avisa que o movimento foi pequeno");
  });

  test("gatilho em eixo que não chega ao fim (0,9) e solta em -1 a partir do 0 do Chrome", () => {
    const r = runCapture(withAxes([0, 0, 0, 0, 0]), [withAxes([0, 0, 0, 0, 0]), withAxes([0, 0, 0, 0, 0.9]), withAxes([0, 0, 0, 0, -1])]);
    assert.deepEqual(r.bindings, [{ a: 4, dir: 1, rest: -1 }]);
  });

  test("gatilho em eixo de índice alto (a20, depois de eixos de sensor)", () => {
    const axes = (v) => Array.from({ length: 22 }, (_, j) => (j === 20 ? v : 0));
    const r = runCapture(withAxes(axes(-1)), [withAxes(axes(-1)), withAxes(axes(1)), withAxes(axes(-1))]);
    assert.deepEqual(r.bindings, [{ a: 20, dir: 1, rest: -1 }]);
  });
});

describe("calibração: Select, Start e captura ampla", () => {
  test("Select e Start em índices fora do padrão (13, 17, 24) são capturados", () => {
    for (const i of [13, 17, 24]) {
      const r = runCapture(pad({ nButtons: 25 }), [pad({ nButtons: 25 }), press(pad({ nButtons: 25 }), i), pad({ nButtons: 25 })]);
      assert.deepEqual(r.bindings, [{ b: i }], `índice ${i}`);
    }
  });

  test("REPRODUÇÃO: eixos de sensor (giroscópio) variando o tempo todo não travam a captura", () => {
    // Manete com 4 eixos normais e 6 de sensor (a4..a9) que nunca param.
    const gyro = (k, extra = {}) => {
      const gp = pad({ nButtons: 17, axes: [0, 0, 0, 0, ...Array.from({ length: 6 }, (_, j) => Math.sin(k * 0.7 + j) * 0.4)] });
      for (const [i, v] of Object.entries(extra)) gp.buttons[i] = v;
      return gp;
    };
    const baseline = G.createBaseline();
    for (let k = 0; !baseline.feed(G.snapshot(gyro(k))); k++);
    const base = baseline.result();
    assert.deepEqual(plain(base.noisy), [4, 5, 6, 7, 8, 9], "sensores detectados no repouso");
    const r = runCapture(gyro(0), [(k) => gyro(k), (k) => gyro(k + 6, { 9: { pressed: true, value: 1 } }), (k) => gyro(k + 12)], "button", 6, base);
    assert.deepEqual(r.bindings, [{ b: 9 }], "Start capturado mesmo com o giroscópio mexendo");
  });

  test("sensor não visto na medição de repouso: em ~2 s passa a ser ignorado e a captura segue", () => {
    const shaky = (k, extra) => {
      const gp = pad({ nButtons: 17, axes: [0, 0, 0, 0, Math.sin(k) * 0.5] });
      if (extra !== undefined) gp.buttons[8] = { pressed: true, value: 1 };
      return gp;
    };
    // Repouso medido parado (sem o sensor variar).
    const base = G.baselineFrom(G.snapshot(pad({ nButtons: 17, axes: [0, 0, 0, 0, 0] })));
    const r = runCapture(pad(), [(k) => shaky(k), (k) => shaky(k + 200, 1), (k) => shaky(k + 300)], "button", 130, base);
    assert.ok(r.noisy.includes(4), "eixo inquieto tratado como sensor");
    assert.deepEqual(r.bindings, [{ b: 8 }], "Select capturado");
  });

  test("botão preso em repouso não bloqueia: é ignorado até ser solto, depois vale", () => {
    const stuck = () => press(pad(), 3);
    const r = runCapture(stuck(), [stuck(), idle(), press(idle(), 3), idle()]);
    assert.deepEqual(r.bindings, [{ b: 3 }], "depois de solto, o botão 3 é capturado normalmente");
    const blocked = runCapture(stuck(), [stuck(), press(stuck(), 8), stuck()]);
    assert.deepEqual(blocked.bindings, [{ b: 8 }], "outro botão funciona com o 3 preso");
  });
});

describe("diagnóstico ao vivo", () => {
  test("lista botões (pressed/touched/valor > 0,15) e eixos fora do repouso, sem os sensores", () => {
    const base = { rest: [0, 0, -1, 9 / 7, 0], noisy: [4], stuck: [] };
    const gp = pad({ nButtons: 20, axes: [0.1, 0.5, -1, -1, 0.9] });
    gp.buttons[8] = { pressed: true, value: 1 };
    gp.buttons[12] = { pressed: false, touched: true, value: 0 };
    gp.buttons[19] = { pressed: false, value: 0.3 };
    gp.buttons[2] = { pressed: false, value: 0.1 };
    const act = plain(G.describeActivity(base, G.snapshot(gp)));
    assert.deepEqual(act.buttons.map((b) => b.i), [8, 12, 19]);
    assert.deepEqual(act.axes.map((a) => a.j), [1, 3], "a1 mexeu, a3 é chapéu apontando; a0 dentro do limiar; a2 em repouso");
    assert.deepEqual(act.noisy, [4]);
  });

  test("medição de repouso: média, sensores e botões presos", () => {
    const b = G.createBaseline(4);
    const frames = [[0, -1, 0.3], [0, -1, -0.3], [0, -1, 0.3], [0, -1, -0.3]];
    frames.forEach((axes, k) => {
      const gp = pad({ axes });
      if (k === 0) gp.buttons[5] = { pressed: true, value: 1 };
      assert.equal(b.feed(G.snapshot(gp)), k === 3);
    });
    const r = plain(b.result());
    assert.deepEqual(r.rest, [0, -1, 0]);
    assert.deepEqual(r.noisy, [2]);
    assert.deepEqual(r.stuck, [5]);
  });

  test("lê todos os índices até o limite, e não além (sanitização)", () => {
    const snap = G.snapshot({ buttons: Array.from({ length: 200 }, () => ({ pressed: true, value: 1 })), axes: Array.from({ length: 200 }, () => 1) });
    assert.equal(snap.buttons.length, 32);
    assert.equal(snap.axes.length, 32);
  });
});

describe("calibração: outros controles", () => {
  test("botão, direção de chapéu (sem diagonal) e analógico", () => {
    assert.deepEqual(runCapture(idle(), [idle(), press(idle(), 2), idle()]).bindings, [{ b: 2 }]);
    const hatRest = withAxes([0, 0, 9 / 7]);
    assert.deepEqual(runCapture(hatRest, [hatRest, withAxes([0, 0, 1 - 2 / 7]), hatRest]).bindings, [{ hat: 2, dir: "left" }]);
    assert.deepEqual(runCapture(hatRest, [hatRest, withAxes([0, 0, -1 + 2 / 7]), hatRest]).bindings, [], "diagonal não vale");
    assert.deepEqual(runCapture(idle(), [idle(), withAxes([-0.95, 0, 0, 0]), idle()], "stick").bindings, [{ a: 0, dir: -1 }]);
  });

  test("passo de analógico ignora eixo de gatilho (repouso -1)", () => {
    const r = runCapture(withAxes([0, -1]), [withAxes([0, -1]), withAxes([0, 1]), withAxes([0, -1])], "stick");
    assert.deepEqual(r.bindings, []);
  });

  test("exige soltar tudo antes de ouvir: começar com botão apertado não captura", () => {
    const held = press(idle(), 3);
    const r = runCapture(held, [held, held], "button", 10);
    assert.deepEqual(r.bindings, []);
  });
});

describe("perfil calibrado junto ao automático", () => {
  const STD = () => G.BUILTIN_BY_ID.standard;

  test("calibrar só L2/R2 mantém todo o resto do perfil automático", () => {
    const p = G.mergeProfile(STD(), { triggers: { LT: [{ a: 4, dir: 1, rest: -1 }], RT: [{ a: 5, dir: -1, rest: -1 }] } });
    assert.deepEqual(plain(p.triggers), { LT: [{ a: 4, dir: 1, rest: -1 }], RT: [{ a: 5, dir: -1, rest: -1 }] });
    assert.deepEqual(plain(p.buttons.A), [{ b: 0 }]);
    assert.deepEqual(plain(p.sticks), plain(STD().sticks));
  });

  test("gatilho calibrado no eixo do analógico direito: o analógico antigo sai (sem fantasma)", () => {
    const p = G.mergeProfile(STD(), { triggers: { RT: [{ a: 3, dir: 1, rest: -1 }] } });
    assert.equal(p.sticks.RY, undefined, "eixo 3 agora é gatilho");
    assert.deepEqual(plain(p.sticks.RX), { a: 2, inv: false });
    const reader = G.createReader(p);
    const gp = pad({ axes: [0, 0, 0, -1] });
    const s = reader.read(gp);
    assert.deepEqual([s.RT, s.RY], [0, 0], "em repouso, nada se mexe");
  });

  test("botão calibrado sai do controle que o usava no perfil antigo", () => {
    const p = G.mergeProfile(STD(), { triggers: { LT: [{ b: 4 }] } });
    assert.equal(p.buttons.LB, undefined, "o botão 4 agora é L2");
    assert.deepEqual(plain(p.triggers.LT), [{ b: 4 }]);
  });

  test("pares legítimos ficam: D-Pad no mesmo eixo e outras direções do chapéu", () => {
    const hid = G.mergeProfile(G.BUILTIN_BY_ID["android-hid"], { buttons: { DPAD_LEFT: [{ a: 6, dir: -1, rest: 0 }] } });
    assert.deepEqual(plain(hid.buttons.DPAD_RIGHT), [{ a: 6, dir: 1, rest: 0 }]);
    const di = G.mergeProfile(G.BUILTIN_BY_ID.dinput, { buttons: { DPAD_UP: [{ hat: 9, dir: "up" }] } });
    assert.deepEqual(plain(di.buttons.DPAD_DOWN), [{ hat: 9, dir: "down" }]);
  });

  test("gatilho num eixo que o perfil antigo lia como D-Pad: o D-Pad desse eixo sai", () => {
    const p = G.mergeProfile(G.BUILTIN_BY_ID["android-hid"], { triggers: { LT: [{ a: 6, dir: 1, rest: -1 }] } });
    assert.equal(p.buttons.DPAD_LEFT, undefined);
    assert.equal(p.buttons.DPAD_RIGHT, undefined);
    assert.deepEqual(plain(p.buttons.DPAD_UP), [{ a: 7, dir: -1, rest: 0 }], "o outro eixo do D-Pad fica");
  });

  test("calibração adulterada não passa pela junção", () => {
    const p = G.mergeProfile(STD(), { triggers: { LT: [{ a: 999, dir: 1, rest: -1 }], RT: "x" }, buttons: { __proto__: { A: [] } } });
    assert.deepEqual(plain(p.triggers), plain(STD().triggers), "nada válido: fica o automático");
  });
});

describe("leitura dos gatilhos calibrados", () => {
  test("eixo com repouso +1: solto = 0, metade = 0,5, fundo = 1", () => {
    const p = G.validateProfile({ triggers: { RT: [{ a: 0, dir: -1, rest: -1 }] } });
    const reader = G.createReader(p);
    const gp = pad({ axes: [1] });
    assert.equal(reader.read(gp).RT, 0);
    gp.axes[0] = 0;
    assert.equal(reader.read(gp).RT, 0.5);
    gp.axes[0] = -1;
    assert.equal(reader.read(gp).RT, 1);
  });

  test("botão digital com pressed=true e valor baixo conta como apertado", () => {
    const reader = G.createReader(G.validateProfile({ buttons: { LB: [{ b: 6 }] } }));
    const gp = pad();
    gp.buttons[6] = { pressed: true, value: 0.2 };
    assert.equal(reader.read(gp).buttons.LB, true);
  });
});

describe("calibração (perfil completo)", () => {

  test("perfil calibrado reproduz o que o usuário apertou", () => {
    const calibrated = G.validateProfile({
      buttons: { A: [{ b: 7 }], DPAD_UP: [{ hat: 9, dir: "up" }] },
      triggers: { RT: [{ a: 4, dir: 1, rest: -1 }] },
      sticks: { LX: { a: 2, inv: true } },
    });
    const gp = pad({ mapping: "", nButtons: 10, axes: [0, 0, 0, 0, -1, 0, 0, 0, 0, 9 / 7] });
    const reader = G.createReader(calibrated);
    reader.read(gp);
    press(gp, 7);
    gp.axes[9] = -1;
    gp.axes[4] = 1;
    gp.axes[2] = -1;
    const s = reader.read(gp);
    assert.deepEqual(pressedNames(s), ["A", "DPAD_UP"]);
    assert.equal(s.RT, 1);
    assert.equal(s.LX, 1, "eixo invertido: esquerda física = direita lógica, como calibrado");
  });
});
