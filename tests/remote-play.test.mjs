// Remote Play no celular (src/composables/remotePlay.ts), v0.5.3.
// Importa o TypeScript direto: precisa do Node 22.18+.
import test from "node:test";
import assert from "node:assert/strict";
import {
  bitrateRequest,
  clampOpacity,
  EDGE_SWIPE_PX,
  EDGE_ZONE_PX,
  isEdgeSwipe,
  latencyLevel,
  MAX_VIEWER_WIDTH,
  maxWidthRequest,
  MIN_VIEWER_WIDTH,
  nativePacket,
  viewerMaxWidth,
  OPACITY_DEFAULT,
  OPACITY_MAX,
  OPACITY_MIN,
  orderVideoCodecs,
  profileById,
  profileMaxWidth,
  PROFILES,
  withSeq,
} from "../src/composables/remotePlay.ts";

test("perfis: quatro opções, padrão de latência mínima e pedido que o PC entende", () => {
  assert.deepEqual(
    PROFILES.map((p) => p.id),
    ["competitive", "light", "balanced", "saver"],
  );
  assert.equal(profileById("nao-existe").id, "competitive", "valor salvo inválido volta ao padrão");
  assert.equal(profileById(undefined).jitterMs, 0, "latência mínima não põe buffer extra");
  // Mesmo formato de `parse_control` em src-tauri/src/stream/sender.rs.
  assert.equal(bitrateRequest(profileById("saver")), '{"type":"maxBitrate","bps":4000000}');
  assert.equal(bitrateRequest(profileById("competitive")), '{"type":"maxBitrate","bps":null}');
  // Do mais rápido ao mais estável: o buffer cresce e a taxa cai.
  const [a, , b, c] = PROFILES;
  assert.ok(a.jitterMs < b.jitterMs && b.jitterMs < c.jitterMs);
  assert.ok(b.maxBitrate > c.maxBitrate && a.maxBitrate === null);
});

test("(v0.5.8) perfil 🐢 Aparelho leve: sem buffer extra e imagem de até 1280 px", () => {
  const light = profileById("light");
  assert.equal(light.jitterMs, 0);
  assert.equal(bitrateRequest(light), '{"type":"maxBitrate","bps":8000000}');
  assert.equal(profileMaxWidth(1920, light), 1280, "tela grande: o perfil manda");
  assert.equal(profileMaxWidth(1024, light), 1024, "tela menor que o perfil: a tela manda");
  assert.equal(profileMaxWidth(null, light), 1280);
  // Os outros perfis não mexem na resolução.
  assert.equal(profileMaxWidth(1920, profileById("competitive")), 1920);
  assert.equal(profileMaxWidth(null, profileById("saver")), null);
});

test("opacidade dos botões: faixa, arredondamento e valores salvos quebrados", () => {
  assert.equal(clampOpacity(0.5), 0.5);
  assert.equal(clampOpacity("0.8"), 0.8, "vem do localStorage como texto");
  assert.equal(clampOpacity(0), OPACITY_MIN, "nunca some de vez");
  assert.equal(clampOpacity(7), OPACITY_MAX);
  assert.equal(clampOpacity(0.333), 0.33);
  for (const bad of [null, undefined, "", "abc", NaN, Infinity, {}]) assert.equal(clampOpacity(bad), OPACITY_DEFAULT, String(bad));
});

test("codecs: HEVC, depois H.264 (packetization-mode=1 antes), depois o resto sem perder nenhum", () => {
  const caps = [
    { mimeType: "video/VP8" },
    { mimeType: "video/rtx", sdpFmtpLine: "apt=96" },
    { mimeType: "video/H264", sdpFmtpLine: "profile-level-id=42e01f;packetization-mode=0" },
    { mimeType: "video/H264", sdpFmtpLine: "profile-level-id=42e01f;packetization-mode=1" },
    { mimeType: "video/AV1" },
    { mimeType: "video/H265" },
    { mimeType: "video/red" },
  ];
  const out = orderVideoCodecs(caps);
  assert.equal(out.length, caps.length, "nenhum codec é descartado (rtx/red continuam)");
  assert.deepEqual(
    out.map((c) => `${c.mimeType}${c.sdpFmtpLine?.includes("mode=1") ? "+pm1" : ""}`),
    ["video/H265", "video/H264+pm1", "video/H264", "video/VP8", "video/rtx", "video/AV1", "video/red"],
  );
  assert.deepEqual(caps[0], { mimeType: "video/VP8" }, "a lista original não é alterada");
});

test("entrada: troca só a sequência e valida o pacote vindo do Rust", () => {
  const p = new Uint8Array(16).fill(9);
  const q = withSeq(p, 0x1234);
  assert.equal(q[14], 0x34);
  assert.equal(q[15], 0x12);
  assert.deepEqual([...q.slice(0, 14)], [...p.slice(0, 14)]);
  assert.equal(p[14], 9, "não altera o original");
  assert.equal(withSeq(p, 70000)[15], (70000 >> 8) & 0xff);
  assert.throws(() => withSeq(new Uint8Array(15), 0));

  assert.deepEqual([...nativePacket(Array(16).fill(1))], Array(16).fill(1));
  assert.equal(nativePacket(Array(15).fill(1)), null);
  assert.equal(nativePacket([...Array(15).fill(0), 256]), null);
  assert.equal(nativePacket([...Array(15).fill(0), 1.5]), null);
  assert.equal(nativePacket("x".repeat(16)), null);
});

test("(v0.5.4) largura máxima pedida ao PC: lado maior da tela em pixels físicos, dentro da faixa", () => {
  assert.equal(viewerMaxWidth(800, 1280, 1.5), 1920, "tablet em retrato: o lado maior conta");
  assert.equal(viewerMaxWidth(915, 412, 2.625), 2402);
  assert.equal(viewerMaxWidth(100, 50, 1), MIN_VIEWER_WIDTH);
  assert.equal(viewerMaxWidth(8000, 4000, 2), MAX_VIEWER_WIDTH);
  assert.equal(viewerMaxWidth(1280, 800, NaN), 1280, "sem devicePixelRatio: 1");
  assert.equal(viewerMaxWidth(undefined, null, 2), null);
  // Mesmo formato de `parse_control` em src-tauri/src/stream/sender.rs.
  assert.equal(maxWidthRequest(1920), '{"type":"maxWidth","px":1920}');
  assert.equal(maxWidthRequest(null), '{"type":"maxWidth","px":null}');
});

test("gesto da borda direita e cor do indicador de latência", () => {
  const w = 800;
  assert.equal(isEdgeSwipe(w - 5, 200, w - 5 - EDGE_SWIPE_PX, 210, w), true);
  assert.equal(isEdgeSwipe(w - EDGE_ZONE_PX - 10, 200, 100, 200, w), false, "começou longe da borda");
  assert.equal(isEdgeSwipe(w - 5, 200, w - 30, 200, w), false, "andou pouco");
  assert.equal(isEdgeSwipe(w - 5, 100, w - 5 - EDGE_SWIPE_PX, 300, w), false, "foi mais na vertical");
  assert.equal(isEdgeSwipe(NaN, 0, 0, 0, w), false);

  assert.equal(latencyLevel(12), "good");
  assert.equal(latencyLevel(40), "good");
  assert.equal(latencyLevel(65), "fair");
  assert.equal(latencyLevel(140), "poor");
  assert.equal(latencyLevel(null), "unknown");
});
