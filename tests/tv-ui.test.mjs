// (v0.6.0) Página da TV (src-tauri/tv/) num navegador de verdade (Chrome/Edge headless).
// Um servidor HTTP + WebSocket mínimo, em Node, faz o papel do PC: serve a página e conversa
// com ela no /tv/ws. Confere a rota escolhida, o código, a aprovação, a recusa, o fim da
// transmissão, a criação do MediaSource na rota MSE e que a página não tem erro de script.
//
// Uso:  npm run test:tv   (precisa de Chrome, Edge ou Chromium; veja tests/support/browser.mjs)

import { test } from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { launchBrowser, sleep } from "./support/browser.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const FILES = {
  "/tv": ["src-tauri/tv/index.html", "text/html; charset=utf-8"],
  "/tv.js": ["src-tauri/tv/tv.js", "text/javascript; charset=utf-8"],
  "/tv.css": ["src-tauri/tv/tv.css", "text/css; charset=utf-8"],
  "/tokens.css": ["src/styles/tokens.css", "text/css; charset=utf-8"],
};

/** Quadro WebSocket do servidor para o navegador (sem máscara). */
function frame(opcode, payload) {
  const len = payload.length;
  const head = len < 126 ? Buffer.from([0x80 | opcode, len]) : len < 65536 ? Buffer.from([0x80 | opcode, 126, len >> 8, len & 255]) : null;
  if (!head) {
    const h = Buffer.alloc(10);
    h[0] = 0x80 | opcode;
    h[1] = 127;
    h.writeBigUInt64BE(BigInt(len), 2);
    return Buffer.concat([h, payload]);
  }
  return Buffer.concat([head, payload]);
}

/** Lê quadros de texto do navegador (com máscara). Suficiente para mensagens pequenas. */
function readFrames(buf, onText) {
  let off = 0;
  while (buf.length - off >= 2) {
    const op = buf[off] & 0x0f;
    let len = buf[off + 1] & 0x7f;
    let p = off + 2;
    if (len === 126) {
      if (buf.length < p + 2) break;
      len = buf.readUInt16BE(p);
      p += 2;
    } else if (len === 127) {
      if (buf.length < p + 8) break;
      len = Number(buf.readBigUInt64BE(p));
      p += 8;
    }
    if (buf.length < p + 4 + len) break;
    const mask = buf.subarray(p, p + 4);
    const data = Buffer.from(buf.subarray(p + 4, p + 4 + len));
    for (let i = 0; i < data.length; i++) data[i] ^= mask[i % 4];
    if (op === 1) onText(data.toString("utf8"));
    off = p + 4 + len;
  }
  return buf.subarray(off);
}

/** O "PC": serve a página e guarda as mensagens recebidas da TV. */
function startPc() {
  const received = [];
  const sockets = [];
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://x");
    const f = FILES[url.pathname];
    if (!f) return res.writeHead(404).end();
    res.writeHead(200, { "content-type": f[1] });
    res.end(fs.readFileSync(path.join(ROOT, f[0])));
  });
  server.on("upgrade", (req, socket) => {
    const accept = crypto.createHash("sha1").update(req.headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
    socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
    let pending = Buffer.alloc(0);
    socket.on("data", (d) => {
      pending = readFrames(Buffer.concat([pending, d]), (t) => received.push(JSON.parse(t)));
    });
    socket.on("error", () => {});
    sockets.push(socket);
  });
  const send = (obj) => sockets.at(-1).write(frame(1, Buffer.from(JSON.stringify(obj))));
  const sendBinary = (buf) => sockets.at(-1).write(frame(2, buf));
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve({ server, received, sockets, send, sendBinary })));
}

async function until(fn, what, ms = 8000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = await fn();
    if (v) return v;
    await sleep(50);
  }
  throw new Error(`tempo esgotado: ${what}`);
}

test("a página da TV pede, mostra o código, é aprovada e reage ao PC", async (t) => {
  const pc = await startPc();
  const port = pc.server.address().port;
  const browser = await launchBrowser();
  t.after(async () => {
    await browser.close();
    pc.sockets.forEach((s) => s.destroy());
    pc.server.close();
  });
  // Guarda qualquer erro de script da página (inclusive dentro de callbacks).
  await browser.call("Page.addScriptToEvaluateOnNewDocument", {
    source: "window.__ptaErrors=[];window.addEventListener('error',function(e){window.__ptaErrors.push(String(e.message))});",
  });
  const text = (id) => browser.evaluate(`document.getElementById(${JSON.stringify(id)}).textContent`);

  await browser.call("Page.navigate", { url: `http://127.0.0.1:${port}/tv` });
  const hello = await until(() => pc.received.find((m) => m.type === "hello"), "hello da TV");
  assert.equal(hello.route, "webrtc", "o Chrome tem WebRTC: rota de menor atraso");
  assert.ok(typeof hello.name === "string" && hello.name.length > 0);
  assert.equal(hello.resume, undefined, "primeira vez: sem token");

  pc.send({ type: "code", code: "4821" });
  await until(async () => (await text("code")) === "4821", "código na tela");
  assert.match(await text("title"), /Confirme no PC/);

  pc.send({ type: "approved", resume: "ab".repeat(32), name: "TV" });
  await until(async () => /aprovada/i.test(await text("title")), "aprovada");
  assert.equal(await browser.evaluate("sessionStorage.getItem('ptaTvResume')"), "ab".repeat(32), "token guardado só na sessão");
  assert.equal(await browser.evaluate("document.getElementById('code').hidden"), true);

  // Rota MSE: o MediaSource é criado com o tipo pedido (vídeo + AAC).
  pc.send({ type: "mseInit", codec: "avc1.42E01F", audio: true, width: 1280, height: 720 });
  await until(() => browser.evaluate("document.getElementById('video').src.indexOf('blob:') === 0"), "vídeo ligado ao MediaSource");
  assert.match(await text("message"), /1280×720/);
  pc.sendBinary(Buffer.from([0, 0, 0, 8, 0x66, 0x74, 0x79, 0x70])); // dados quaisquer: não pode quebrar a página

  pc.send({ type: "streamStop", sid: 1, reason: "" });
  await until(async () => /encerrada/i.test(await text("title")), "fim da transmissão");
  assert.equal(await browser.evaluate("document.getElementById('video').hasAttribute('src')"), false);

  pc.send({ type: "kicked" });
  await until(async () => /Desconectada/.test(await text("title")), "desconectada pelo PC");
  assert.equal(await browser.evaluate("sessionStorage.getItem('ptaTvResume')"), null, "token apagado");
  assert.equal(await browser.evaluate("document.getElementById('retry').hidden"), false);

  assert.deepEqual(await browser.evaluate("window.__ptaErrors"), [], "sem erro de script");
});

test("?modo=mse força a rota compatível e a recusa mostra o motivo", async (t) => {
  const pc = await startPc();
  const port = pc.server.address().port;
  const browser = await launchBrowser();
  t.after(async () => {
    await browser.close();
    pc.sockets.forEach((s) => s.destroy());
    pc.server.close();
  });
  await browser.call("Page.navigate", { url: `http://127.0.0.1:${port}/tv?modo=mse` });
  const hello = await until(() => pc.received.find((m) => m.type === "hello"), "hello da TV");
  assert.equal(hello.route, "mse");
  pc.send({ type: "rejected", reason: "O PC recusou ou não respondeu a tempo." });
  await until(() => browser.evaluate("/recusou/.test(document.getElementById('message').textContent)"), "motivo da recusa");
  assert.equal(await browser.evaluate("document.getElementById('retry').hidden"), false);
});
