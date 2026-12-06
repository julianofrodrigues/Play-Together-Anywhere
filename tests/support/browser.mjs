// Navegador headless para testar a página do controle, sem dependências:
// abre o Chrome/Edge instalado e conversa com ele pelo DevTools Protocol (CDP).
//
// Requer Node 22+ (WebSocket nativo). O navegador é procurado em CHROME_PATH
// e nos caminhos padrão de Chrome, Edge e Chromium.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";

const CALL_TIMEOUT_MS = 10_000;

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function findBrowser() {
  const fromEnv = process.env.CHROME_PATH;
  if (fromEnv && fs.existsSync(fromEnv)) return fromEnv;
  const pf = process.env.PROGRAMFILES || "C:/Program Files";
  const pf86 = process.env["PROGRAMFILES(X86)"] || "C:/Program Files (x86)";
  const local = process.env.LOCALAPPDATA || "";
  const candidates = [
    `${pf}/Google/Chrome/Application/chrome.exe`,
    `${pf86}/Google/Chrome/Application/chrome.exe`,
    `${local}/Google/Chrome/Application/chrome.exe`,
    `${pf86}/Microsoft/Edge/Application/msedge.exe`,
    `${pf}/Microsoft/Edge/Application/msedge.exe`,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
  ];
  for (const dir of (process.env.PATH || "").split(path.delimiter)) {
    for (const name of ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"]) {
      candidates.push(path.join(dir, name));
    }
  }
  return candidates.find((c) => c && fs.existsSync(c)) || null;
}

/**
 * Espera a porta de depuração e a aba inicial, e abre o WebSocket dela.
 * A aba pode demorar a aparecer na lista logo depois de o navegador abrir.
 */
async function connectToPage(profile) {
  const portFile = path.join(profile, "DevToolsActivePort");
  let port;
  for (let i = 0; i < 100 && !port; i++) {
    await sleep(100);
    if (fs.existsSync(portFile)) port = Number(fs.readFileSync(portFile, "utf8").split("\n")[0]);
  }
  if (!port) throw new Error("O navegador não abriu a porta de depuração.");

  let page;
  for (let i = 0; i < 50 && !page; i++) {
    try {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
    } catch {
      /* ainda subindo */
    }
    if (!page) await sleep(100);
  }
  if (!page) throw new Error("O navegador não mostrou nenhuma aba.");

  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = () => reject(new Error("Falha ao conectar no DevTools da aba."));
  });
  return socket;
}

/** Abre o navegador e devolve uma sessão CDP ligada a uma aba. */
export async function launchBrowser() {
  if (typeof WebSocket !== "function") {
    throw new Error("Estes testes precisam do Node 22 ou mais novo (WebSocket nativo).");
  }
  const exe = findBrowser();
  if (!exe) {
    throw new Error("Chrome, Edge ou Chromium não encontrado. Defina CHROME_PATH com o caminho do navegador.");
  }
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), "pta-ui-test-"));
  const proc = spawn(exe, [
    "--headless=new",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "about:blank",
  ], { stdio: "ignore" });

  let socket;
  try {
    socket = await connectToPage(profile);
  } catch (e) {
    // Sem isto, o Chrome fica vivo e o `node --test` nunca termina.
    proc.kill();
    throw e;
  }

  let nextId = 0;
  const pending = new Map();
  socket.onmessage = (msg) => {
    const data = JSON.parse(msg.data);
    const waiter = data.id && pending.get(data.id);
    if (!waiter) return;
    pending.delete(data.id);
    if (data.error) waiter.reject(new Error(`${waiter.method}: ${data.error.message}`));
    else waiter.resolve(data.result);
  };

  function call(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = ++nextId;
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`${method}: sem resposta em ${CALL_TIMEOUT_MS} ms`));
      }, CALL_TIMEOUT_MS);
      pending.set(id, {
        method,
        resolve: (v) => (clearTimeout(timer), resolve(v)),
        reject: (e) => (clearTimeout(timer), reject(e)),
      });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }

  /** Avalia `expression` na página e devolve o valor (lança se der exceção). */
  async function evaluate(expression) {
    const r = await call("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) {
      throw new Error(`Erro na página: ${r.exceptionDetails.exception?.description || r.exceptionDetails.text}`);
    }
    return r.result.value;
  }

  async function close() {
    try {
      socket.close();
    } catch {
      /* já fechado */
    }
    proc.kill();
    await sleep(300);
    fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }

  try {
    await call("Page.enable");
    await call("Runtime.enable");
  } catch (e) {
    await close();
    throw e;
  }
  return { call, evaluate, close };
}
