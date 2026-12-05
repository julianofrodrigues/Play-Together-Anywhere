// Testes da página do controle (src-tauri/controller/) num navegador real.
//
// Abre a página num Chrome/Edge headless que emula um celular em paisagem com
// tela de toque, e dispara toques reais pelo DevTools Protocol. O WebSocket é
// substituído por um falso que só registra os pacotes enviados, então o PC não
// é necessário. A página é servida com a mesma CSP do servidor do app.
//
// Uso:  npm run test:controller        (Node 22+ e Chrome, Edge ou Chromium)

import { test, before, after, describe } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { launchBrowser, sleep } from "./support/browser.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const VIEWPORT = { width: 844, height: 390 }; // celular comum deitado

// Mesmos valores de src-tauri/src/protocol.rs.
const BTN = {
  DPAD_UP: 0x0001, DPAD_DOWN: 0x0002, DPAD_LEFT: 0x0004, DPAD_RIGHT: 0x0008,
  START: 0x0010, SELECT: 0x0020, LS: 0x0040, RS: 0x0080, LB: 0x0100, RB: 0x0200,
  HOME: 0x0400, A: 0x1000, B: 0x2000, X: 0x4000, Y: 0x8000,
};
const FLAG_PHYSICAL = 0x01;
const FLAG_DINPUT = 0x02;

const THEMES = ["dark-redmagic", "light-xbox360"];
const MODES = ["xinput", "dinput"];
const BUTTONS = ["LB", "RB", "LS", "RS", "SELECT", "HOME", "START", "A", "B", "X", "Y"];
const TRIGGERS = ["lt", "rt"];

// ---------------------------------------------------------------------------
// Servidor estático com as mesmas rotas e a mesma CSP de src-tauri/src/server.rs
// ---------------------------------------------------------------------------

const ROUTES = {
  "/": ["src-tauri/controller/index.html", "text/html; charset=utf-8"],
  "/controller.js": ["src-tauri/controller/controller.js", "text/javascript; charset=utf-8"],
  "/controller.css": ["src-tauri/controller/controller.css", "text/css; charset=utf-8"],
  "/tokens.css": ["src/styles/tokens.css", "text/css; charset=utf-8"],
};

let server;
let origin;

function startServer() {
  server = http.createServer((req, res) => {
    const route = ROUTES[new URL(req.url, "http://x").pathname];
    if (!route) return res.writeHead(404).end();
    const headers = { "content-type": route[1] };
    if (route[0].endsWith(".html")) {
      headers["content-security-policy"] =
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; " +
        `connect-src 'self' ws://${req.headers.host}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`;
    }
    res.writeHead(200, headers).end(fs.readFileSync(path.join(ROOT, route[0])));
  });
  return new Promise((r) => server.listen(0, "127.0.0.1", () => {
    origin = `http://127.0.0.1:${server.address().port}`;
    r();
  }));
}

// ---------------------------------------------------------------------------
// Página
// ---------------------------------------------------------------------------

let browser;
let initScriptId;

/** Roda antes do controller.js: WebSocket falso, manete falsa e preferências salvas. */
function initScript({ theme, mode }) {
  return `
    try {
      ${theme === undefined ? "" : `localStorage.setItem("pta.theme", ${JSON.stringify(theme)});`}
      ${mode === undefined ? "" : `localStorage.setItem("pta.mode", ${JSON.stringify(mode)});`}
      sessionStorage.setItem("pta.resume", "chave-de-teste");
    } catch {}
    window.__sent = [];
    window.__urls = [];
    window.__csp = [];
    document.addEventListener("securitypolicyviolation", (e) => window.__csp.push(e.violatedDirective + " " + e.blockedURI));
    class FakeWebSocket {
      constructor(url) {
        window.__urls.push(url);
        this.readyState = 0;
        this.bufferedAmount = 0;
        setTimeout(() => {
          this.readyState = 1;
          this.onmessage?.({ data: JSON.stringify({ type: "welcome", slot: 1, resume: "r", padError: null }) });
        }, 10);
      }
      send(buf) { window.__sent.push(Array.from(new Uint8Array(buf))); }
      close() {}
    }
    FakeWebSocket.OPEN = 1;
    window.WebSocket = FakeWebSocket;
    // Manete física falsa, controlada pelos testes por window.__pad.
    window.__pad = null;
    Object.defineProperty(navigator, "getGamepads", { configurable: true, value: () => [window.__pad] });
    Element.prototype.requestFullscreen = () => Promise.resolve();
  `;
}

async function openController(options = {}) {
  const { call, evaluate } = browser;
  if (initScriptId) await call("Page.removeScriptToEvaluateOnNewDocument", { identifier: initScriptId });
  initScriptId = (await call("Page.addScriptToEvaluateOnNewDocument", { source: initScript(options) })).identifier;
  await call("Page.navigate", { url: `${origin}/` });
  for (let i = 0; i < 50; i++) {
    await sleep(60);
    const ready = await evaluate(`document.readyState === "complete" && !!document.getElementById("pad") && !document.getElementById("pad").hidden`).catch(() => false);
    if (ready) return;
  }
  throw new Error("A página do controle não abriu o controle.");
}

const evaluate = (expr) => browser.evaluate(expr);

async function rectOf(selector) {
  return JSON.parse(await evaluate(`JSON.stringify(document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect())`));
}

const center = (r) => [r.left + r.width / 2, r.top + r.height / 2];

function touch(type, points) {
  return browser.call("Input.dispatchTouchEvent", {
    type,
    touchPoints: points.map(([x, y], i) => ({ x, y, id: i + 1, radiusX: 6, radiusY: 6 })),
  });
}

async function packets() {
  const raw = await evaluate("JSON.stringify(window.__sent)");
  return JSON.parse(raw).map((b) => {
    const v = new DataView(new Uint8Array(b).buffer);
    return {
      length: b.length, version: v.getUint8(0), flags: v.getUint8(1), buttons: v.getUint16(2, true),
      lt: v.getUint8(4), rt: v.getUint8(5), lx: v.getInt16(6, true), ly: v.getInt16(8, true),
    };
  });
}

const clearPackets = () => evaluate("window.__sent.length = 0; true");
const lastPacket = async () => (await packets()).at(-1);

// ---------------------------------------------------------------------------

before(async () => {
  await startServer();
  browser = await launchBrowser();
  await browser.call("Emulation.setDeviceMetricsOverride", {
    ...VIEWPORT, deviceScaleFactor: 3, mobile: true, screenOrientation: { type: "landscapePrimary", angle: 90 },
  });
  await browser.call("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
});

after(async () => {
  await browser?.close();
  server?.close();
});

// ---------------------------------------------------------------------------
// Flicker
// ---------------------------------------------------------------------------

/**
 * Aperta o controle no centro e "treme" o dedo rente à borda (1 px para dentro),
 * como num toque real. Devolve quantas vezes a classe do botão mudou e se o
 * botão chegou a ser solto e apertado de novo nos pacotes enviados.
 */
async function pressAndJitter(selector, isPressed) {
  await evaluate(`
    window.__classChanges = 0;
    window.__observer?.disconnect();
    window.__observer = new MutationObserver((ms) => (window.__classChanges += ms.length));
    window.__observer.observe(document.querySelector(${JSON.stringify(selector)}), { attributes: true, attributeFilter: ["class"] });
    true`);
  await clearPackets();
  const r = await rectOf(selector);
  const [cx, cy] = center(r);
  await touch("touchStart", [[cx, cy]]);
  await sleep(30);
  const steps = 40;
  for (let k = 0; k < steps; k++) {
    const a = (k / steps) * Math.PI * 2;
    await touch("touchMove", [[cx + Math.cos(a) * (r.width / 2 - 1), cy + Math.sin(a) * (r.height / 2 - 1)]]);
    await sleep(5);
  }
  await touch("touchEnd", []);
  await sleep(80);
  const changes = await evaluate("window.__classChanges");
  const seq = (await packets()).map(isPressed);
  const bounced = seq.some((p, i) => p && seq.slice(0, i).includes(true) && seq.slice(0, i).at(-1) === false);
  return { changes, bounced, everPressed: seq.includes(true) };
}

describe("toque sem flicker (botão não solta nem pisca com o dedo na borda)", () => {
  for (const theme of THEMES) {
    for (const mode of MODES) {
      test(`${theme} / ${mode}`, async () => {
        await openController({ theme, mode });
        const failures = [];
        const controls = [
          ...BUTTONS.map((b) => [`[data-btn="${b}"]`, (p) => (p.buttons & BTN[b]) !== 0]),
          ...TRIGGERS.map((t) => [`[data-trigger="${t}"]`, (p) => p[t] > 0]),
        ];
        for (const [selector, isPressed] of controls) {
          const r = await pressAndJitter(selector, isPressed);
          // Exatamente 2 mudanças de classe: apertou e soltou.
          if (r.changes !== 2 || r.bounced || !r.everPressed) failures.push(`${selector} ${JSON.stringify(r)}`);
        }
        assert.deepEqual(failures, []);
      });
    }
  }

  test("o estado pressionado não muda o tamanho nem a posição do botão", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    for (const name of ["RB", "LS"]) {
      const sel = `[data-btn="${name}"]`;
      const before = await rectOf(sel);
      const [x, y] = center(before);
      await touch("touchStart", [[x, y]]);
      await sleep(120); // mais que a transição do CSS
      const during = await rectOf(sel);
      await touch("touchEnd", []);
      for (const k of ["left", "top", "width", "height"]) assert.equal(during[k], before[k], `${name}.${k}`);
    }
  });
});

// ---------------------------------------------------------------------------
// Toque: funcionalidades que já existiam (regressão)
// ---------------------------------------------------------------------------

describe("toque (regressão)", () => {
  test("multitoque: A + RB + analógico esquerdo ao mesmo tempo", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    const a = center(await rectOf('[data-btn="A"]'));
    const rb = center(await rectOf('[data-btn="RB"]'));
    const stick = await rectOf('[data-stick="left"]');
    const s = center(stick);
    await touch("touchStart", [a]);
    await touch("touchStart", [a, rb]);
    await touch("touchStart", [a, rb, s]);
    await touch("touchMove", [a, rb, [s[0] + stick.width / 2, s[1]]]);
    await sleep(80);
    const p = await lastPacket();
    await touch("touchEnd", []);
    assert.equal(p.buttons, BTN.A | BTN.RB);
    assert.ok(p.lx > 30000, `lx=${p.lx}`);
    await sleep(80);
    assert.deepEqual([(await lastPacket()).buttons, (await lastPacket()).lx], [0, 0]);
  });

  test("arrastar o dedo de X para A troca o botão pressionado", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    const [x0, y0] = center(await rectOf('[data-btn="X"]'));
    const [x1, y1] = center(await rectOf('[data-btn="A"]'));
    await touch("touchStart", [[x0, y0]]);
    for (let k = 1; k <= 10; k++) await touch("touchMove", [[x0 + ((x1 - x0) * k) / 10, y0 + ((y1 - y0) * k) / 10]]);
    await sleep(80);
    assert.equal((await lastPacket()).buttons, BTN.A);
    assert.equal(await evaluate(`document.querySelector('[data-btn="X"]').classList.contains("is-down")`), false);
    await touch("touchEnd", []);
  });

  test("D-Pad: diagonal e troca de direção sem soltar", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    const r = await rectOf("[data-dpad]");
    const [cx, cy] = center(r);
    await touch("touchStart", [[cx + r.width * 0.4, cy - r.height * 0.4]]);
    await sleep(60);
    assert.equal((await lastPacket()).buttons, BTN.DPAD_UP | BTN.DPAD_RIGHT);
    await touch("touchMove", [[cx - r.width * 0.4, cy]]);
    await sleep(60);
    assert.equal((await lastPacket()).buttons, BTN.DPAD_LEFT);
    await touch("touchEnd", []);
    await sleep(60);
    assert.equal((await lastPacket()).buttons, 0);
  });
});

// ---------------------------------------------------------------------------
// Rótulos e ícones
// ---------------------------------------------------------------------------

const textOf = (sel) => evaluate(`document.querySelector(${JSON.stringify(sel)}).innerText.trim()`);

describe("rótulos", () => {
  test("Select, Start e Home iguais nos dois layouts", async () => {
    for (const mode of MODES) {
      await openController({ theme: "dark-redmagic", mode });
      assert.equal(await textOf('[data-btn="SELECT"]'), "⧉ Select", mode);
      assert.equal(await textOf('[data-btn="START"]'), "☰ Start", mode);
      assert.equal(await textOf('[data-btn="HOME"]'), "Home", mode);
    }
  });

  test("ombros e botões de ação mudam com o layout", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    assert.deepEqual(
      [await textOf('[data-trigger="lt"]'), await textOf('[data-btn="LB"]'), await textOf('[data-btn="RB"]'), await textOf('[data-trigger="rt"]'), await textOf('[data-btn="Y"]')],
      ["LT", "LB", "RB", "RT", "Y"],
    );
    await openController({ theme: "dark-redmagic", mode: "dinput" });
    assert.deepEqual(
      [await textOf('[data-trigger="lt"]'), await textOf('[data-btn="LB"]'), await textOf('[data-btn="RB"]'), await textOf('[data-trigger="rt"]')],
      ["L2", "L1", "R1", "R2"],
    );
    // Botões de ação mostram só o símbolo SVG, sem letra.
    for (const b of ["A", "B", "X", "Y"]) assert.equal(await textOf(`[data-btn="${b}"]`), "", b);
  });
});

describe("ícones do PlayStation", () => {
  test("centralizados no botão e com a mesma proporção do ✕", async () => {
    await openController({ theme: "dark-redmagic", mode: "dinput" });
    const info = JSON.parse(await evaluate(`JSON.stringify(["A","B","X","Y"].map((b) => {
      const btn = document.querySelector('[data-btn="' + b + '"]');
      const svg = btn.querySelector("svg");
      const br = btn.getBoundingClientRect(), sr = svg.getBoundingClientRect();
      const shape = svg.firstElementChild.getBBox();
      return { b, visible: getComputedStyle(svg).display !== "none",
        dx: (sr.left + sr.width / 2) - (br.left + br.width / 2), dy: (sr.top + sr.height / 2) - (br.top + br.height / 2),
        size: sr.width, cx: shape.x + shape.width / 2, cy: shape.y + shape.height / 2, w: shape.width, h: shape.height };
    }))`));
    const cross = info.find((i) => i.b === "A");
    for (const i of info) {
      assert.ok(i.visible, `${i.b} visível`);
      assert.ok(Math.abs(i.dx) < 0.75 && Math.abs(i.dy) < 0.75, `${i.b} centralizado no botão: ${JSON.stringify(i)}`);
      assert.equal(i.size, cross.size, `${i.b} mesma caixa do ✕`);
      assert.ok(Math.abs(i.cx - 12) <= 0.5 && Math.abs(i.cy - 12) <= 0.5, `${i.b} centralizado no desenho: ${JSON.stringify(i)}`);
      const extent = Math.max(i.w, i.h) / Math.max(cross.w, cross.h);
      assert.ok(extent >= 0.9 && extent <= 1.2, `${i.b} proporção ${extent.toFixed(2)} em relação ao ✕`);
    }
  });
});

// ---------------------------------------------------------------------------
// Cores
// ---------------------------------------------------------------------------

/** Lê as variáveis de um tema direto do src/styles/tokens.css do PC. */
function pcTokens(theme) {
  const css = fs.readFileSync(path.join(ROOT, "src/styles/tokens.css"), "utf8");
  const at = css.indexOf(`:root[data-theme="${theme}"]`);
  const block = css.slice(css.indexOf("{", at) + 1, css.indexOf("}", at));
  const out = {};
  for (const m of block.matchAll(/--([\w-]+):\s*([^;]+);/g)) out[m[1]] = m[2].trim().toLowerCase();
  return out;
}

const cssVar = (name) => evaluate(`getComputedStyle(document.documentElement).getPropertyValue("--${name}").trim().toLowerCase()`);

/** Todas as cores usadas no controle (texto, fundo, borda, traço do SVG). */
async function controlColors() {
  return JSON.parse(await evaluate(`JSON.stringify([...document.querySelectorAll("#pad *, #pad")]
    .filter((e) => e.getClientRects().length)
    .flatMap((e) => { const s = getComputedStyle(e);
      return [s.color, s.backgroundColor, s.borderTopColor, s.stroke].map((c) => [e.dataset.btn || e.id || e.className.baseVal || e.className || e.tagName, c]); }))`));
}

function isGreen(color) {
  const m = /rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)/.exec(color);
  if (!m || m[4] === "0") return false;
  const [r, g, b] = [m[1], m[2], m[3]].map(Number);
  return g > r + 30 && g > b + 30;
}

describe("cores", () => {
  for (const theme of THEMES) {
    test(`paleta do celular igual à do PC (${theme})`, async () => {
      await openController({ theme, mode: "xinput" });
      const pc = pcTokens(theme);
      for (const name of ["bg", "surface", "surface-raised", "border", "border-strong", "text", "text-muted", "accent", "accent-bright"]) {
        assert.equal(await cssVar(name), pc[name], `--${name}`);
      }
    });

    test(`sem verde no layout PlayStation (${theme})`, async () => {
      await openController({ theme, mode: "dinput" });
      const green = (await controlColors()).filter(([, c]) => isGreen(c));
      assert.deepEqual(green, []);
    });
  }

  test("tema Claro + PlayStation usa destaque azul; tema Claro + Xbox mantém o verde do PC", async () => {
    await openController({ theme: "light-xbox360", mode: "dinput" });
    assert.equal(await cssVar("accent"), "#0b5cc4");
    assert.equal(await cssVar("border-strong"), "#0b5cc4");
    await openController({ theme: "light-xbox360", mode: "xinput" });
    assert.equal(await cssVar("accent"), pcTokens("light-xbox360").accent);
  });

  test("tema Escuro: contornos vermelhos de 2 px e fundo sem preto absoluto", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    const s = JSON.parse(await evaluate(`JSON.stringify((() => { const st = getComputedStyle(document.querySelector('[data-btn="RB"]')); return { w: st.borderTopWidth, c: st.borderTopColor }; })())`));
    assert.deepEqual(s, { w: "2px", c: "rgb(185, 28, 28)" });
    assert.notEqual(await cssVar("bg"), "#000000");
  });
});

// ---------------------------------------------------------------------------
// Protocolo, barra do topo e manete física
// ---------------------------------------------------------------------------

describe("pacotes e barra do topo", () => {
  test("Home em XInput e ✕ em D-Input: versão 1, 16 bytes, bit de modo", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    assert.match(await evaluate("window.__urls[0]"), /[?&]mode=xinput(&|$)/);
    await clearPackets();
    await touch("touchStart", [center(await rectOf('[data-btn="HOME"]'))]);
    await sleep(60);
    let p = await lastPacket();
    await touch("touchEnd", []);
    assert.deepEqual([p.length, p.version, p.buttons, p.flags & FLAG_DINPUT], [16, 1, BTN.HOME, 0]);

    await openController({ theme: "dark-redmagic", mode: "dinput" });
    assert.match(await evaluate("window.__urls[0]"), /[?&]mode=dinput(&|$)/);
    await touch("touchStart", [center(await rectOf('[data-btn="A"]'))]);
    await sleep(60);
    p = await lastPacket();
    await touch("touchEnd", []);
    assert.deepEqual([p.buttons, p.flags & FLAG_DINPUT], [BTN.A, FLAG_DINPUT]);
  });

  test("botões de modo e tema trocam, salvam e mudam o pacote", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    await clearPackets();
    await evaluate(`document.getElementById("btn-layout").click(); document.getElementById("btn-theme").click(); true`);
    await sleep(80);
    assert.equal(await evaluate("document.documentElement.dataset.layout"), "playstation");
    assert.equal(await evaluate("document.documentElement.dataset.theme"), "light-xbox360");
    assert.equal(await evaluate(`localStorage.getItem("pta.mode")`), "dinput");
    assert.equal(await evaluate(`localStorage.getItem("pta.theme")`), "light-xbox360");
    assert.equal((await lastPacket()).flags & FLAG_DINPUT, FLAG_DINPUT);
  });

  test("todo controle recebe o toque em toda a sua área (nada por cima)", async () => {
    for (const mode of MODES) {
      await openController({ theme: "dark-redmagic", mode });
      const blocked = JSON.parse(await evaluate(`JSON.stringify((() => {
        const out = [];
        for (const el of document.querySelectorAll("[data-btn],[data-trigger],[data-stick],[data-dpad]")) {
          const r = el.getBoundingClientRect();
          const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
          // Centro e 8 pontos a 80% do raio (dentro até dos botões redondos).
          const pts = [[cx, cy]];
          for (let k = 0; k < 8; k++) { const a = k * Math.PI / 4; pts.push([cx + Math.cos(a) * r.width * 0.4, cy + Math.sin(a) * r.height * 0.4]); }
          for (const [x, y] of pts) {
            const hit = document.elementFromPoint(x, y);
            const owner = hit && hit.closest("[data-btn],[data-trigger],[data-stick],[data-dpad]");
            if (owner !== el) out.push((el.dataset.btn || el.dataset.trigger || el.dataset.stick || "dpad") + " coberto por " + (hit ? hit.id || hit.className || hit.tagName : "nada"));
          }
        }
        return out;
      })())`));
      assert.deepEqual(blocked, [], mode);
    }
  });

  test("a barra do topo não fica sobre nenhum controle", async () => {
    for (const mode of MODES) {
      await openController({ theme: "dark-redmagic", mode });
      const overlaps = JSON.parse(await evaluate(`JSON.stringify((() => {
        const bar = document.querySelector(".bar").getBoundingClientRect();
        return [...document.querySelectorAll("[data-btn],[data-trigger],[data-stick],[data-dpad]")].filter((e) => {
          const r = e.getBoundingClientRect();
          return r.left < bar.right && r.right > bar.left && r.top < bar.bottom && r.bottom > bar.top;
        }).map((e) => e.dataset.btn || e.dataset.trigger || "outro");
      })())`));
      assert.deepEqual(overlaps, [], mode);
    }
  });
});

describe("manete física (regressão)", () => {
  test("conectar esconde os botões da tela; desconectar os devolve", async () => {
    await openController({ theme: "dark-redmagic", mode: "dinput" });
    await evaluate(`
      const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
      buttons[0] = { pressed: true, value: 1 };   // A / ✕
      buttons[16] = { pressed: true, value: 1 };  // Home
      window.__pad = { index: 0, id: "Manete de teste", connected: true, mapping: "standard", buttons, axes: [0, 0, 0, 0] };
      true`);
    await sleep(120);
    assert.equal(await evaluate(`document.getElementById("touch").hidden`), true);
    assert.equal(await evaluate(`document.getElementById("physical").hidden`), false);
    let p = await lastPacket();
    assert.deepEqual([p.buttons, p.flags], [BTN.A | BTN.HOME, FLAG_PHYSICAL | FLAG_DINPUT]);

    await evaluate("window.__pad = null; true");
    await sleep(120);
    assert.equal(await evaluate(`document.getElementById("touch").hidden`), false);
    p = await lastPacket();
    assert.deepEqual([p.buttons, p.flags], [0, FLAG_DINPUT]);
  });
});

// ---------------------------------------------------------------------------
// Segurança
// ---------------------------------------------------------------------------

describe("segurança", () => {
  test("valores salvos adulterados voltam ao padrão e não viram HTML", async () => {
    await openController({ theme: '"><img src=x onerror="window.__xss=1">', mode: "<script>window.__xss=1</script>" });
    assert.equal(await evaluate("document.documentElement.dataset.theme"), "dark-redmagic");
    assert.equal(await evaluate("document.documentElement.dataset.layout"), "xbox");
    assert.match(await evaluate("window.__urls[0]"), /[?&]mode=xinput(&|$)/);
    assert.equal(await evaluate("document.querySelectorAll('img, script:not([src])').length"), 0);
    assert.equal(await evaluate("window.__xss"), undefined);
  });

  test("nenhuma violação da CSP do servidor ao usar o controle", async () => {
    for (const theme of THEMES) {
      for (const mode of MODES) {
        await openController({ theme, mode });
        await touch("touchStart", [center(await rectOf('[data-stick="left"]'))]);
        await touch("touchMove", [[100, 200]]);
        await touch("touchEnd", []);
        await evaluate(`document.getElementById("btn-theme").click(); true`);
        await sleep(60);
        assert.deepEqual(JSON.parse(await evaluate("JSON.stringify(window.__csp)")), [], `${theme}/${mode}`);
      }
    }
  });

  test("o token do QR Code sai da barra de endereço", async () => {
    await openController({ theme: "dark-redmagic", mode: "xinput" });
    await browser.call("Page.navigate", { url: `${origin}/?t=segredo123` });
    await sleep(400);
    assert.equal(await evaluate("location.search"), "");
    assert.equal(await evaluate("location.href.includes('segredo123')"), false);
  });
});
