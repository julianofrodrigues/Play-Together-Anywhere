// (v0.6.0) Escolha do som da transmissão (src/composables/audioChoice.ts).
// Importa o TypeScript direto: precisa do Node 22.18+.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  buildChoice,
  CHAT_PACKAGES,
  defaultMode,
  loadAudioPrefs,
  MAX_EXCLUDED_APPS,
  parseAppList,
  saveAudioPrefs,
  validExe,
} from "../src/composables/audioChoice.ts";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

test("nomes de executável seguem as mesmas regras do Rust", () => {
  assert.equal(validExe("  Discord.exe "), "Discord.exe");
  assert.equal(validExe("Call of Duty (x64).EXE"), "Call of Duty (x64).EXE");
  for (const bad of ["", ".exe", "Discord", "C:\\Apps\\Discord.exe", "../x.exe", "a/b.exe", "x\u0000.exe", "a\nb.exe", ".hidden.exe", "a..b.exe"]) {
    assert.equal(validExe(bad), null, JSON.stringify(bad));
  }
  assert.equal(validExe(`${"a".repeat(64)}.exe`), null);
});

test("a lista de apps aceita vírgula, ponto e vírgula e linhas, sem repetidos", () => {
  assert.deepEqual(parseAppList("Discord.exe, discord.EXE; TeamSpeak.exe\nfoo"), {
    apps: ["Discord.exe", "TeamSpeak.exe"],
    invalid: ["foo"],
  });
  const many = Array.from({ length: 20 }, (_, i) => `a${i}.exe`).join(",");
  assert.equal(parseAppList(many).apps.length, MAX_EXCLUDED_APPS);
});

test("o pedido montado bate com a fonte", () => {
  assert.deepEqual(buildChoice("window", true, "", ""), { kind: "window" });
  assert.equal(buildChoice("window", false, "", ""), null, "tela inteira não tem som da janela");
  assert.deepEqual(buildChoice("system", false, "", ""), { kind: "system" });
  assert.equal(buildChoice("app", true, "", ""), null, "falta escolher o app");
  assert.deepEqual(buildChoice("app", true, "Jogo.exe", ""), { kind: "app", exe: "Jogo.exe" });
  assert.deepEqual(buildChoice("exclude", false, "", "Discord.exe"), { kind: "exclude", apps: ["Discord.exe"] });
  assert.equal(buildChoice("exclude", false, "", ""), null);
  assert.equal(buildChoice("exclude", false, "", "Discord.exe, rm -rf"), null, "um nome ruim recusa a lista");
});

test("o padrão é o som da janela, e o PC sem o Discord na tela inteira", () => {
  assert.equal(defaultMode(true), "window");
  assert.equal(defaultMode(false), "exclude");
  assert.equal(defaultMode(false, "window"), "exclude");
  assert.equal(defaultMode(false, "system"), "system");
  assert.equal(defaultMode(true, "app"), "app");
});

test("as preferências salvas são conferidas ao ler", () => {
  const mem = new Map();
  const storage = { getItem: (k) => mem.get(k) ?? null, setItem: (k, v) => mem.set(k, v) };
  assert.deepEqual(loadAudioPrefs(storage), { mode: "window", excluded: "Discord.exe", mobileExclude: true });
  saveAudioPrefs(storage, { mode: "system", excluded: "TeamSpeak.exe", mobileExclude: false });
  assert.deepEqual(loadAudioPrefs(storage), { mode: "system", excluded: "TeamSpeak.exe", mobileExclude: false });
  mem.set("pta.audio", JSON.stringify({ mode: "hack", excluded: 3, mobileExclude: "x" }));
  assert.deepEqual(loadAudioPrefs(storage), { mode: "window", excluded: "Discord.exe", mobileExclude: true });
  mem.set("pta.audio", "{quebrado");
  assert.equal(loadAudioPrefs(storage).mode, "window");
  assert.equal(loadAudioPrefs(null).mode, "window");
});

test("os apps de conversa do Android são os mesmos do <queries> do manifesto", () => {
  const manifest = fs.readFileSync(path.join(ROOT, "src-tauri/plugins/pta-controller/android/src/main/AndroidManifest.xml"), "utf8");
  const declared = [...manifest.matchAll(/<package android:name="([^"]+)"/g)].map((m) => m[1]).sort();
  assert.deepEqual(CHAT_PACKAGES.map((p) => p.pkg).sort(), declared);
});
