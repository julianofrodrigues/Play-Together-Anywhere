// (v0.6.0) Página da TV (src-tauri/tv/tv.js): escolha da rota, nome, som estéreo e "ao vivo".
// O arquivo é um script comum de navegador (ES5); aqui roda num contexto isolado do Node, sem
// `document`, então só as funções puras (`PtaTv`) são carregadas.
//
// Uso:  npm run test:tv

import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SOURCE = fs.readFileSync(path.join(ROOT, "src-tauri/tv/tv.js"), "utf8");

function load() {
  const sandbox = {};
  vm.runInNewContext(SOURCE, sandbox, { filename: "tv.js" });
  return sandbox.PtaTv;
}
const T = load();
const plain = (x) => JSON.parse(JSON.stringify(x));

test("a página usa só ES5 (abre em navegadores de TV antigos)", () => {
  const code = SOURCE.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "").replace(/"(?:[^"\\]|\\.)*"/g, '""');
  for (const [what, re] of [
    ["let/const", /\b(let|const)\s/],
    ["arrow function", /=>/],
    ["template string", /`/],
    ["class", /\bclass\s+[A-Z]/],
    ["async/await", /\b(async|await)\b/],
    ["spread", /\.\.\.[a-z]/i],
  ]) {
    assert.ok(!re.test(code), `tv.js não pode usar ${what}`);
  }
});

test("a rota é escolhida pelo que o navegador suporta, e pode ser forçada", () => {
  const both = { webrtc: true, mse: true };
  assert.equal(T.chooseRoute(both, ""), "webrtc", "WebRTC primeiro (menor atraso)");
  assert.equal(T.chooseRoute({ webrtc: false, mse: true }, ""), "mse");
  assert.equal(T.chooseRoute({ webrtc: true, mse: false }, ""), "webrtc");
  assert.equal(T.chooseRoute({ webrtc: false, mse: false }, ""), null);
  assert.equal(T.chooseRoute(both, "?modo=mse"), "mse");
  assert.equal(T.chooseRoute(both, "?x=1&modo=2"), "mse");
  assert.equal(T.chooseRoute(both, "?modo=WEBRTC"), "webrtc");
  // Forçar uma rota que o navegador não tem cai na outra.
  assert.equal(T.chooseRoute({ webrtc: false, mse: true }, "?modo=webrtc"), "mse");
  assert.equal(T.chooseRoute({ webrtc: true, mse: false }, "?modo=mse"), "webrtc");
  assert.equal(T.chooseRoute(both, "?modo=qualquer"), "webrtc");
});

test("o nome da TV vem do navegador", () => {
  assert.equal(T.detectName("Mozilla/5.0 (Web0S; Linux/SmartTV) AppleWebKit/537.36 Chrome/108"), "TV LG");
  assert.equal(T.detectName("Mozilla/5.0 (SMART-TV; Linux; Tizen 6.0) AppleWebKit/537.36 SamsungBrowser/4.0"), "TV Samsung");
  assert.equal(T.detectName("Mozilla/5.0 (Linux; Android 11; BRAVIA 4K) Chrome/96"), "TV Sony");
  assert.equal(T.detectName("Mozilla/5.0 (Linux; Android 9; AFTMM) AppleWebKit/537.36"), "Fire TV");
  assert.equal(T.detectName(""), "TV");
});

test("a resposta WebRTC pede Opus estéreo sem duplicar", () => {
  const sdp = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=rtpmap:111 opus/48000/2\r\na=fmtp:111 minptime=10;useinbandfec=1\r\n";
  const out = T.stereoAnswer(sdp);
  assert.match(out, /a=fmtp:111 minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1/);
  assert.equal(T.stereoAnswer(out), out, "já estéreo: não muda");
  const noFmtp = "v=0\r\na=rtpmap:96 opus/48000/2\r\n";
  assert.match(T.stereoAnswer(noFmtp), /a=rtpmap:96 opus\/48000\/2\r\na=fmtp:96 stereo=1;sprop-stereo=1/);
  assert.equal(T.stereoAnswer("v=0\r\n"), "v=0\r\n", "sem Opus: igual");
});

test("a TV fica perto do ao vivo: pula com atraso grande, acelera com atraso médio", () => {
  assert.deepEqual(plain(T.liveEdge(10, 9.95)), { seek: null, rate: 1 });
  assert.deepEqual(plain(T.liveEdge(10, 9.5)), { seek: null, rate: 1.1 });
  const far = T.liveEdge(10, 7);
  assert.equal(far.rate, 1);
  assert.ok(Math.abs(far.seek - 9.9) < 1e-9);
});

test("o tipo do SourceBuffer leva vídeo e, se houver, o AAC", () => {
  assert.equal(T.mseMime("avc1.42E01F", true), 'video/mp4; codecs="avc1.42E01F,mp4a.40.2"');
  assert.equal(T.mseMime("avc1.64002A", false), 'video/mp4; codecs="avc1.64002A"');
});

test("a página HTML só carrega arquivos do próprio PC", () => {
  const html = fs.readFileSync(path.join(ROOT, "src-tauri/tv/index.html"), "utf8");
  assert.ok(!/https?:\/\//.test(html), "sem recursos externos");
  assert.ok(!/<script>[^<]/.test(html), "sem script inline (o CSP só permite 'self')");
  assert.ok(!/\son[a-z]+=/.test(html), "sem handlers inline");
  assert.match(html, /<script src="\/tv\.js"><\/script>/);
});
