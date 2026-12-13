// (v0.5.4) Repasse dos celulares pareados no aparelho que assiste (src/composables/relay.ts).
// Importa o TypeScript direto: precisa do Node 22.18+.
import test from "node:test";
import assert from "node:assert/strict";
import {
  isNeutral,
  NEUTRAL_REPEATS,
  RELAY_HEARTBEAT_MS,
  RELAY_PAD_BASE,
  RelayBuffer,
  relayPacket,
  relayPadIndex,
} from "../src/composables/relay.ts";
import { inputMessage } from "../src/composables/streamMetrics.ts";

const pkt = (buttons = 0, flags = 0) => {
  const p = Array(16).fill(0);
  p[0] = 1;
  p[1] = flags;
  p[2] = buttons & 0xff;
  p[3] = buttons >> 8;
  return p;
};

test("slot 1 a 4 do hub vira a manete 4 a 7 do canal (igual a RELAY_PAD_BASE do sender.rs)", () => {
  assert.equal(RELAY_PAD_BASE, 4);
  assert.deepEqual([1, 2, 3, 4].map(relayPadIndex), [4, 5, 6, 7]);
  for (const bad of [0, 5, -1, 1.5, "1", null, NaN]) assert.equal(relayPadIndex(bad), null, String(bad));
  // A mensagem resultante é aceita pelo formato do canal (0 a 7).
  assert.equal(inputMessage(relayPadIndex(4), Uint8Array.from(pkt()))[0], 7);
});

test("segurança: pacote do evento fora do formato é descartado", () => {
  assert.ok(relayPacket(pkt()));
  assert.equal(relayPacket(pkt().slice(0, 15)), null);
  assert.equal(relayPacket([...pkt().slice(0, 15), 256]), null);
  assert.equal(relayPacket([...pkt().slice(0, 15), -1]), null);
  assert.equal(relayPacket([2, ...pkt().slice(1)]), null, "versão desconhecida");
  assert.equal(relayPacket("x".repeat(16)), null);
  const b = new RelayBuffer();
  assert.equal(b.push(9, pkt(1)), false, "slot inexistente");
  assert.equal(b.push(1, [1, 2, 3]), false);
  assert.equal(b.size, 0);
});

test("envia o que mudou na hora, reenvia a cada 100 ms e numera cada celular à parte", () => {
  const b = new RelayBuffer();
  b.push(1, pkt(0x1000));
  b.push(3, pkt(0x2000));
  const first = b.due(0);
  assert.deepEqual(
    first.map((s) => s.index),
    [4, 6],
  );
  assert.equal(first[0].packet[2] | (first[0].packet[3] << 8), 0x1000);
  assert.deepEqual(b.due(RELAY_HEARTBEAT_MS - 1), [], "sem mudança e antes do reenvio: nada");
  const again = b.due(RELAY_HEARTBEAT_MS);
  assert.equal(again.length, 2, "reenvio periódico (o canal não retransmite)");
  // A sequência cresce por celular (o PC descarta pacotes mais velhos por manete).
  const seq = (p) => p[14] | (p[15] << 8);
  assert.equal(seq(again[0].packet), seq(first[0].packet) + 1);
  // Mudou: sai na hora, mesmo antes do intervalo.
  b.push(1, pkt(0x4000));
  assert.deepEqual(
    b.due(RELAY_HEARTBEAT_MS + 1).map((s) => s.index),
    [4],
  );
});

test("estado neutro sai algumas vezes e depois para; soltar tudo zera os celulares ativos", () => {
  const b = new RelayBuffer();
  b.push(2, pkt(0, 0x03));
  let t = 0;
  for (let i = 0; i < NEUTRAL_REPEATS; i++) {
    assert.equal(b.due(t).length, 1);
    t += RELAY_HEARTBEAT_MS;
  }
  assert.equal(b.size, 0, "celular parado não fica ocupando o canal");

  b.push(1, pkt(0x1000, 0x02));
  b.push(4, pkt(0x0010));
  const release = b.release();
  assert.deepEqual(
    release.map((r) => r.index),
    [4, 7],
  );
  assert.ok(release.every((r) => isNeutral(r.packet)));
  assert.equal(release[0].packet[1], 0x02, "mantém o modo (D-Input) ao soltar");
  assert.equal(b.size, 0);
  assert.deepEqual(b.due(10_000), []);
});
