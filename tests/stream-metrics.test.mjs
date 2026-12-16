// Métricas e canal de entrada do player de transmissão (src/composables/streamMetrics.ts).
// Importa o TypeScript direto: precisa do Node 22.18+ (remoção de tipos habilitada por padrão).
import test from "node:test";
import assert from "node:assert/strict";
import {
  bottleneck,
  bottleneckText,
  classifyRoute,
  inputMessage,
  isPrivateAddress,
  MAX_PAD_INDEX,
  preferStereoOpus,
  readMetrics,
  routeLabel,
} from "../src/composables/streamMetrics.ts";

const cand = (id, candidateType, address) => ({ id, type: "local-candidate", candidateType, address });

function report({ local, remote, rtt = 0.02, video = {} }) {
  return [
    { id: "T", type: "transport", selectedCandidatePairId: "P" },
    { id: "P", type: "candidate-pair", localCandidateId: "L", remoteCandidateId: "R", currentRoundTripTime: rtt, state: "succeeded" },
    { ...local, id: "L" },
    { ...remote, id: "R", type: "remote-candidate" },
    {
      id: "V",
      type: "inbound-rtp",
      kind: "video",
      framesPerSecond: 60,
      frameWidth: 1920,
      frameHeight: 1080,
      jitterBufferDelay: 0,
      jitterBufferEmittedCount: 0,
      totalDecodeTime: 0,
      framesDecoded: 0,
      packetsLost: 0,
      ...video,
    },
  ];
}

test("endereços de rede local e nomes mDNS", () => {
  for (const a of ["192.168.0.10", "10.1.2.3", "172.16.0.1", "172.31.255.1", "169.254.1.1", "abc.local", "fe80::1", "fd00::2"]) {
    assert.equal(isPrivateAddress(a), true, a);
  }
  for (const a of ["172.32.0.1", "8.8.8.8", "200.1.2.3", "2804:14c::1", "", null]) {
    assert.equal(isPrivateAddress(a), false, String(a));
  }
});

test("modo LAN, Internet e TURN pelo par de candidatos escolhido", () => {
  assert.equal(classifyRoute(cand("L", "host", "192.168.0.5"), cand("R", "prflx", "192.168.0.9")), "lan");
  assert.equal(classifyRoute(cand("L", "srflx", "177.10.0.1"), cand("R", "srflx", "189.2.3.4")), "internet");
  assert.equal(classifyRoute(cand("L", "relay", "10.0.0.1"), cand("R", "host", "10.0.0.2")), "relay");
  assert.equal(classifyRoute(undefined, undefined), null);
  assert.equal(routeLabel("lan"), "LAN");
  assert.equal(routeLabel("relay"), "Internet (TURN)");
});

test("FPS, RTT e latência estimada (média do último intervalo)", () => {
  const local = cand("L", "host", "192.168.0.5");
  const remote = cand("R", "host", "192.168.0.9");
  const first = readMetrics(report({ local, remote }), null);
  assert.equal(first.metrics.fps, 60);
  assert.equal(first.metrics.rttMs, 20);
  assert.equal(first.metrics.route, "lan");
  // Primeira leitura: só metade do RTT (ainda não há intervalo para o buffer).
  assert.equal(first.metrics.latencyMs, 10);

  // 60 quadros: buffer de 30 ms e decodificação de 4 ms em média.
  const second = readMetrics(
    report({
      local,
      remote,
      video: { jitterBufferDelay: 1.8, jitterBufferEmittedCount: 60, totalDecodeTime: 0.24, framesDecoded: 60, packetsLost: 3 },
    }),
    first.cursor,
  );
  assert.equal(second.metrics.latencyMs, 10 + 30 + 4);
  assert.equal(second.metrics.lostPackets, 3);
  assert.equal(second.metrics.width, 1920);
});

test("(v0.5.3) codec e decodificação por hardware do vídeo recebido", () => {
  const local = cand("L", "host", "192.168.0.5");
  const remote = cand("R", "host", "192.168.0.9");
  const stats = report({
    local,
    remote,
    video: { codecId: "C", decoderImplementation: "MediaCodec", powerEfficientDecoder: true },
  });
  stats.push({ id: "C", type: "codec", mimeType: "video/H264" });
  const m = readMetrics(stats, null).metrics;
  assert.equal(m.codec, "H264");
  assert.equal(m.decoder, "MediaCodec");
  assert.equal(m.hardwareDecoder, true);
  // Navegador que não informa: nada inventado.
  const none = readMetrics(report({ local, remote }), null).metrics;
  assert.deepEqual([none.codec, none.decoder, none.hardwareDecoder], [null, null, null]);
});

test("(v0.5.8) diagnóstico: FPS que chega, que decodifica e onde está o gargalo", () => {
  const local = cand("L", "host", "192.168.0.5");
  const remote = cand("R", "host", "192.168.0.9");
  const at = (ms, video) => report({ local, remote, rtt: 0.004, video: { timestamp: ms, ...video } });
  const first = readMetrics(at(1000, { framesReceived: 0, framesDecoded: 0 }), null);
  assert.equal(first.metrics.receivedFps, null, "primeira leitura: sem intervalo");
  assert.equal(bottleneck(first.metrics), "unknown");

  // 1 s depois: chegaram 60 quadros, só 20 decodificados, 25 ms por quadro. É o decodificador.
  const slow = readMetrics(
    at(2000, { framesReceived: 60, framesDecoded: 20, totalDecodeTime: 0.5, framesPerSecond: 20 }),
    first.cursor,
  ).metrics;
  assert.deepEqual([slow.receivedFps, slow.decodedFps, slow.decodeMs], [60, 20, 25]);
  assert.equal(bottleneck(slow), "decoder");
  assert.match(bottleneckText("decoder"), /Aparelho leve/);

  // Tudo em dia, mas com perda de pacotes: rede.
  const lossy = readMetrics(
    at(2000, { framesReceived: 60, framesDecoded: 60, totalDecodeTime: 0.12, packetsLost: 4, framesPerSecond: 60 }),
    first.cursor,
  ).metrics;
  assert.equal(bottleneck(lossy), "network");

  // Quadros descartados pelo player: tela.
  const dropped = readMetrics(
    at(2000, { framesReceived: 60, framesDecoded: 60, totalDecodeTime: 0.12, framesDropped: 5, framesPerSecond: 55 }),
    first.cursor,
  ).metrics;
  assert.equal(dropped.droppedFrames, 5);
  assert.equal(bottleneck(dropped), "display");

  // Nada errado.
  const fine = readMetrics(
    at(2000, { framesReceived: 60, framesDecoded: 60, totalDecodeTime: 0.12, framesPerSecond: 60 }),
    first.cursor,
  ).metrics;
  assert.equal(bottleneck(fine), "ok");
  assert.equal(bottleneck(null), "unknown");
});

test("resposta SDP pede Opus estéreo só na linha do Opus", () => {
  const sdp = [
    "v=0",
    "m=audio 9 UDP/TLS/RTP/SAVPF 111",
    "a=rtpmap:111 opus/48000/2",
    "a=fmtp:111 minptime=10;useinbandfec=1",
    "m=video 9 UDP/TLS/RTP/SAVPF 102",
    "a=rtpmap:102 H264/90000",
    "a=fmtp:102 level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f",
    "",
  ].join("\r\n");
  const out = preferStereoOpus(sdp);
  assert.match(out, /a=fmtp:111 minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1\r\n/);
  assert.match(out, /a=fmtp:102 level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f\r\n/);
  // Idempotente, e sem Opus não muda nada.
  assert.equal(preferStereoOpus(out), out);
  assert.equal(preferStereoOpus("v=0\r\n"), "v=0\r\n");
});

test("mensagem do canal input: manete + pacote de 16 bytes", () => {
  const packet = new Uint8Array(16).fill(7);
  const m = inputMessage(2, packet);
  assert.equal(m.length, 17);
  assert.equal(m[0], 2);
  assert.deepEqual([...m.slice(1)], [...packet]);
  // (v0.5.4) 4 a 7: celulares repassados pelo aparelho que assiste. Fora disso, recusado.
  assert.equal(inputMessage(MAX_PAD_INDEX, packet)[0], 7);
  for (const bad of [8, -1, 1.5, NaN, 255]) assert.throws(() => inputMessage(bad, packet), String(bad));
  assert.throws(() => inputMessage(0, new Uint8Array(15)));
});
