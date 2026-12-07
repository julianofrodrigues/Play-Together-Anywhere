// Leitura de convites por Deep Link / QR Code (src/composables/deepLink.ts).
// Importa o TypeScript direto: precisa do Node 22.18+.
import test from "node:test";
import assert from "node:assert/strict";
import { extractInviteLink, inviteHostName, INVITE_WEB_HOST } from "../src/composables/deepLink.ts";

const host = { nick: "Juliano", tag: "0042", public_key: "ab".repeat(32) };
const payload = Buffer.from(JSON.stringify({ v: 1, h: host, t: "cd".repeat(16), e: 1 })).toString("base64url");
const link = `pta1:${payload}`;

test("o texto do QR Code (pta1:...) passa sem alteração", () => {
  assert.equal(extractInviteLink(link), link);
  assert.equal(extractInviteLink(`  ${link}\n`), link);
});

test("o esquema não diferencia maiúsculas, mas o conteúdo sim", () => {
  assert.equal(extractInviteLink(`PTA1:${payload}`), link);
});

test("pta1://... (esquema reescrito pelo sistema) vira pta1:...", () => {
  assert.equal(extractInviteLink(`pta1://${payload}`), link);
  assert.equal(extractInviteLink(`pta1://${payload}/`), link);
});

test("App Link / Universal Link do domínio de convites", () => {
  assert.equal(extractInviteLink(`https://${INVITE_WEB_HOST}/join/${payload}`), link);
});

test("rejeita outros domínios, http, outros caminhos e lixo", () => {
  for (const bad of [
    `https://evil.example/join/${payload}`,
    `http://${INVITE_WEB_HOST}/join/${payload}`,
    `https://${INVITE_WEB_HOST}/other/${payload}`,
    `https://${INVITE_WEB_HOST}/join/`,
    "pta1:",
    "pta1:!!!",
    "pta1a:abc",
    "https://exemplo.com",
    "texto qualquer",
    "",
    null,
    undefined,
    `pta1:${"A".repeat(20_000)}`,
  ]) {
    assert.equal(extractInviteLink(bad), null, String(bad).slice(0, 40));
  }
});

test("inviteHostName lê Nick#ID do link e tolera lixo", () => {
  assert.equal(inviteHostName(link), "Juliano#0042");
  assert.equal(inviteHostName("pta1:abc"), null);
  assert.equal(inviteHostName("http://x"), null);
});
