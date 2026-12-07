// Detecção Desktop x celular (src/composables/usePlatform.ts). O Desktop nunca pode cair em "mobile".
import test from "node:test";
import assert from "node:assert/strict";
import { detectPlatform } from "../src/composables/usePlatform.ts";

const ua = (userAgent, maxTouchPoints = 0) => ({ userAgent, maxTouchPoints });

test("WebView2 do Windows e WebKit do macOS/Linux são desktop", () => {
  assert.equal(detectPlatform(ua("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/126 Edg/126")), "desktop");
  assert.equal(detectPlatform(ua("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15")), "desktop");
  assert.equal(detectPlatform(ua("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15")), "desktop");
});

test("Windows com tela de toque continua desktop", () => {
  assert.equal(detectPlatform(ua("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/126", 10)), "desktop");
});

test("Android, iPhone e iPad são celular", () => {
  assert.equal(detectPlatform(ua("Mozilla/5.0 (Linux; Android 14; Pixel 8) Chrome/126 Mobile")), "mobile");
  assert.equal(detectPlatform(ua("Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15")), "mobile");
  assert.equal(detectPlatform(ua("Mozilla/5.0 (iPad; CPU OS 17_5 like Mac OS X)")), "mobile");
  assert.equal(detectPlatform(ua("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", 5)), "mobile");
});
