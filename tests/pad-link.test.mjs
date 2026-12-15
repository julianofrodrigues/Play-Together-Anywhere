// (v0.5.6) Modo controle direto: reconhecer o QR Code do PC (src/composables/padLinkQr.ts).
// Importa o TypeScript direto: precisa do Node 22.18+. A validação definitiva é do Rust
// (src-tauri/src/pad_link.rs), coberta por `cargo test pad_link`.
import test from "node:test";
import assert from "node:assert/strict";
import { asControllerStatus, padLinkActive, qrKind, wrongQrMessage } from "../src/composables/padLinkQr.ts";

const TOKEN = "0123456789abcdef0123456789abcdef";

test("o QR Code do botão Conectar Controle Celular é reconhecido", () => {
  assert.equal(qrKind(`http://192.168.0.10:47800/?t=${TOKEN}`), "controller");
  assert.equal(qrKind(`  http://10.0.0.5:5000/?x=1&t=${TOKEN}\n`), "controller");
  assert.equal(qrKind(`http://192.168.0.10:47800/?t=${TOKEN.toUpperCase()}`), "controller");
});

test("convites de amigo e outros QR Codes têm mensagem própria", () => {
  assert.equal(qrKind("pta1:eyJ2IjoxfQ"), "invite");
  assert.equal(qrKind("https://links.playtogetheranywhere.app/join/abc"), "invite");
  for (const other of [
    "",
    "https://exemplo.com",
    `https://192.168.0.10:47800/?t=${TOKEN}`,
    `http://pc.local:47800/?t=${TOKEN}`,
    "http://192.168.0.10:47800/?t=curto",
    `http://192.168.0.10:47800/?t=${TOKEN}#x`,
    "x".repeat(600),
    null,
    42,
  ]) {
    assert.equal(qrKind(other), "other", String(other));
  }
  assert.match(wrongQrMessage("invite"), /Entrar na sala de um amigo/);
  assert.match(wrongQrMessage("other"), /Conectar Controle Celular/);
});

test("status do controle direto vira o formato da tela de controle", () => {
  const s = { phase: "reconnecting", host: "192.168.0.10", slot: 2, message: "x", forcedDinput: true, modeNotice: 3 };
  assert.deepEqual(asControllerStatus(s), {
    phase: "connected",
    route: "lan",
    host: "PC 192.168.0.10",
    slot: 2,
    message: "x",
    answerCode: null,
    forcedDinput: true,
    modeNotice: 3,
  });
  assert.equal(asControllerStatus({ ...s, phase: "error", host: null }).phase, "idle");
  assert.equal(asControllerStatus({ ...s, host: null }).host, null);
  for (const [phase, on] of [["idle", false], ["connecting", true], ["connected", true], ["reconnecting", true], ["error", false], ["ended", false]]) {
    assert.equal(padLinkActive({ ...s, phase }), on, phase);
  }
  assert.equal(padLinkActive(null), false);
});
