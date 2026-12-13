// Controle do Play Together Anywhere (roda no navegador do celular).
// Envia o estado do controle ao PC por WebSocket em pacotes binários de
// 16 bytes. O layout está documentado em src-tauri/src/protocol.rs.
"use strict";

(() => {
  // ---------------------------------------------------------------- protocolo
  const BTN = {
    DPAD_UP: 0x0001,
    DPAD_DOWN: 0x0002,
    DPAD_LEFT: 0x0004,
    DPAD_RIGHT: 0x0008,
    START: 0x0010,
    SELECT: 0x0020,
    LS: 0x0040,
    RS: 0x0080,
    LB: 0x0100,
    RB: 0x0200,
    HOME: 0x0400,
    A: 0x1000,
    B: 0x2000,
    X: 0x4000,
    Y: 0x8000,
  };
  const PROTOCOL_VERSION = 1;
  const FLAG_PHYSICAL = 0x01;
  const FLAG_DINPUT = 0x02;
  const HEARTBEAT_MS = 1000;
  /** No máximo um pacote a cada 16 ms (~60 por segundo), mesmo em telas de 120 Hz. */
  const MIN_SEND_INTERVAL_MS = 16;
  const STICK_DEADZONE = 0.08;
  const MAX_RETRY_MS = 8000;
  const GAMEPADS_KEY = "pta.gamepads";

  // Leitura e normalização das manetes físicas: gamepad-map.js.
  const Pad = window.PtaGamepad;

  // Mesmos ids de tema do app do PC (src/composables/useTheme.ts).
  const THEMES = ["dark-redmagic", "light-xbox360"];
  // "xinput" = Xbox 360; "dinput" = DualShock 4 (PlayStation).
  const MODES = ["xinput", "dinput"];

  const $ = (id) => document.getElementById(id);

  // ---------------------------------------------------------------- armazenamento
  // try/catch: navegadores em modo privado podem recusar o storage.
  function storage(kind) {
    return {
      get(k) {
        try {
          return window[kind].getItem(k);
        } catch {
          return null;
        }
      },
      set(k, v) {
        try {
          window[kind].setItem(k, v);
        } catch {
          /* sem persistência */
        }
      },
      del(k) {
        try {
          window[kind].removeItem(k);
        } catch {
          /* sem persistência */
        }
      },
    };
  }
  const local = storage("localStorage");
  const session = storage("sessionStorage");

  function randomId() {
    const b = new Uint8Array(16);
    crypto.getRandomValues(b);
    return Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  }

  const clientId = local.get("pta.cid") || randomId();
  local.set("pta.cid", clientId);

  function defaultName() {
    const ua = navigator.userAgent;
    if (/iPhone/.test(ua)) return "iPhone";
    if (/iPad/.test(ua)) return "iPad";
    if (/Android/.test(ua)) return "Android";
    return "Celular";
  }
  const myName = () => local.get("pta.name") || defaultName();

  // ---------------------------------------------------------------- credenciais
  const params = new URLSearchParams(location.search);
  let token = params.get("t") || session.get("pta.token");
  if (params.get("t")) {
    session.set("pta.token", token);
    // Tira o token da barra de endereço (prints e compartilhamentos).
    history.replaceState(null, "", "/");
  }
  let pin = null;
  let resume = session.get("pta.resume");

  // ---------------------------------------------------------------- estado
  const state = { buttons: 0, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 };
  let seq = 0;
  let dirty = true;
  let lastSent = 0;

  function setState(next) {
    for (const k of Object.keys(state)) {
      if (state[k] !== next[k]) {
        state[k] = next[k];
        dirty = true;
      }
    }
  }

  const neutral = () => ({ buttons: 0, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 });

  // ---------------------------------------------------------------- estado lógico
  //
  // Toque e manete física produzem o mesmo estado lógico: nomes de botão da
  // tela (as chaves de BTN), gatilhos de 0 a 1 e analógicos de -1 a 1, com Y
  // positivo para cima. `commit` é o único lugar que converte para o pacote.

  const emptyLogical = () => ({ buttons: {}, LT: 0, RT: 0, LX: 0, LY: 0, RX: 0, RY: 0 });
  const toU8 = (v) => Math.max(0, Math.min(255, Math.round((Number.isFinite(v) ? v : 0) * 255)));

  function commit(logical) {
    let buttons = 0;
    for (const name of Object.keys(BTN)) if (logical.buttons[name] === true) buttons |= BTN[name];
    setState({
      buttons,
      lt: toU8(logical.LT),
      rt: toU8(logical.RT),
      lx: toI16(logical.LX),
      ly: toI16(logical.LY),
      rx: toI16(logical.RX),
      ry: toI16(logical.RY),
    });
  }

  function encode() {
    const buf = new ArrayBuffer(16);
    const v = new DataView(buf);
    const flags = (physicalIndex !== null ? FLAG_PHYSICAL : 0) | (mode === "dinput" ? FLAG_DINPUT : 0);
    v.setUint8(0, PROTOCOL_VERSION);
    v.setUint8(1, flags);
    v.setUint16(2, state.buttons, true);
    v.setUint8(4, state.lt);
    v.setUint8(5, state.rt);
    v.setInt16(6, state.lx, true);
    v.setInt16(8, state.ly, true);
    v.setInt16(10, state.rx, true);
    v.setInt16(12, state.ry, true);
    v.setUint16(14, seq, true);
    seq = (seq + 1) & 0xffff;
    return buf;
  }

  const toI16 = (v) => Math.max(-32768, Math.min(32767, Math.round((Number.isFinite(v) ? v : 0) * 32767)));

  // ---------------------------------------------------------------- telas
  function showOnly(id) {
    for (const s of ["join", "status", "pad"]) $(s).hidden = s !== id;
    document.body.classList.toggle("playing", id === "pad");
  }

  function showJoin(error) {
    showOnly("join");
    $("name").value = myName();
    $("join-error").textContent = error || "";
    $("pin").focus();
  }

  function showStatus(title, text, canRetry) {
    showOnly("status");
    $("status-title").textContent = title;
    $("status-text").textContent = text || "";
    $("status-retry").hidden = !canRetry;
  }

  function showPad() {
    showOnly("pad");
    requestWakeLock();
  }

  function setWarning(text) {
    $("pad-warning").hidden = !text;
    $("pad-warning").textContent = text || "";
  }

  function setSlot(n) {
    $("slot").textContent = n ? `P${n}` : "P?";
    $("slot").classList.toggle("slot--offline", !n);
  }

  // ---------------------------------------------------------------- tema
  const pick = (value, allowed) => (allowed.includes(value) ? value : allowed[0]);
  let theme = pick(local.get("pta.theme"), THEMES);
  const themeBtn = $("btn-theme");

  function applyTheme() {
    document.documentElement.dataset.theme = theme;
    themeBtn.textContent = theme === "dark-redmagic" ? "🌙 Escuro" : "☀️ Claro";
    // Barra do navegador com a mesma cor do fundo.
    const bg = getComputedStyle(document.documentElement).getPropertyValue("--bg").trim();
    const meta = document.querySelector('meta[name="theme-color"]');
    if (bg && meta) meta.setAttribute("content", bg);
  }

  themeBtn.addEventListener("click", () => {
    theme = theme === "dark-redmagic" ? "light-xbox360" : "dark-redmagic";
    local.set("pta.theme", theme);
    applyTheme();
  });
  applyTheme();

  // ---------------------------------------------------------------- modo XInput / D-Input
  // `preferred` é a escolha do usuário (salva e enviada na URL ao conectar). `mode` é o modo em
  // uso agora: (v0.5.5) com o XInput do PC cheio, o PC põe este controle em D-Input
  // (`reason: "xinputFull"` no welcome/mode) e `mode` muda sem mexer na preferência salva.
  let preferred = pick(local.get("pta.mode"), MODES);
  let mode = preferred;
  const layoutBtn = $("btn-layout");

  // Os textos de cada layout estão no HTML (.for-xbox / .for-ps); o CSS
  // mostra os do layout ativo.
  function applyMode() {
    document.documentElement.dataset.layout = mode === "dinput" ? "playstation" : "xbox";
    layoutBtn.textContent = mode === "dinput" ? "🎮 D-Input (PS)" : "🎮 XInput (Xbox)";
  }

  /**
   * (v0.5.5) Modo informado pelo PC. No welcome ele é sempre o modo real do controle virtual;
   * numa mensagem `mode`, só vale quando vem com `reason` (troca decidida pelo PC). Devolve
   * `true` se o PC pôs este controle em D-Input por falta de vaga no XInput.
   */
  function applyHostMode(msg, fromWelcome) {
    if (!MODES.includes(msg.mode) || (!fromWelcome && !msg.reason)) return false;
    if (mode !== msg.mode) {
      mode = msg.mode;
      applyMode();
      dirty = true;
    }
    return msg.reason === "xinputFull";
  }
  const XINPUT_FULL_TEXT =
    "O PC já tem 4 controles XInput (o limite do Windows). Este controle entrou como D-Input (PlayStation).";

  layoutBtn.addEventListener("click", () => {
    mode = mode === "dinput" ? "xinput" : "dinput";
    preferred = mode;
    local.set("pta.mode", mode);
    applyMode();
    // O próximo pacote leva o novo modo; o PC troca o controle virtual.
    dirty = true;
    vibrate([20, 40, 20]);
  });
  applyMode();

  // ---------------------------------------------------------------- vibração
  const canVibrate = typeof navigator.vibrate === "function";
  let vibrationOn = local.get("pta.vibrate") !== "off";
  const vibrateBtn = $("btn-vibrate");
  vibrateBtn.hidden = !canVibrate;
  vibrateBtn.setAttribute("aria-pressed", String(vibrationOn));
  vibrateBtn.addEventListener("click", () => {
    vibrationOn = !vibrationOn;
    local.set("pta.vibrate", vibrationOn ? "on" : "off");
    vibrateBtn.setAttribute("aria-pressed", String(vibrationOn));
  });

  function vibrate(pattern) {
    if (canVibrate && vibrationOn) {
      try {
        navigator.vibrate(pattern);
      } catch {
        /* alguns navegadores bloqueiam sem gesto do usuário */
      }
    }
  }

  // ---------------------------------------------------------------- tela cheia
  let triedFullscreen = false;
  async function enterFullscreen() {
    const el = document.documentElement;
    try {
      if (!document.fullscreenElement && el.requestFullscreen) await el.requestFullscreen({ navigationUI: "hide" });
      if (screen.orientation && screen.orientation.lock) await screen.orientation.lock("landscape");
    } catch {
      /* iOS e alguns navegadores não permitem */
    }
  }
  const fsBtn = $("btn-fullscreen");
  fsBtn.hidden = !document.documentElement.requestFullscreen;
  fsBtn.addEventListener("click", () => {
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    else enterFullscreen();
  });

  let wakeLock = null;
  async function requestWakeLock() {
    try {
      if ("wakeLock" in navigator && !wakeLock) {
        wakeLock = await navigator.wakeLock.request("screen");
        wakeLock.addEventListener("release", () => (wakeLock = null));
      }
    } catch {
      /* só funciona em HTTPS; sem problema */
    }
  }

  // ---------------------------------------------------------------- conexão
  let ws = null;
  let connected = false;
  let retryTimer = null;
  let retryDelay = 1000;

  function hasCredential() {
    return Boolean(resume || token || pin);
  }

  function connect() {
    clearTimeout(retryTimer);
    // O modo vai na URL para o PC já criar o controle certo (sem um Xbox "fantasma").
    // (v0.5.5) Pede a preferência do usuário: se o PC tinha posto D-Input por falta de vaga,
    // a reconexão tenta o XInput de novo (o welcome diz o modo que ficou).
    const q = new URLSearchParams({ cid: clientId, name: myName(), mode: preferred });
    let used;
    if (resume) {
      q.set("resume", resume);
      used = "resume";
    } else if (token) {
      q.set("t", token);
      used = "token";
    } else if (pin) {
      q.set("pin", pin);
      used = "pin";
    } else {
      showJoin();
      return;
    }

    const proto = location.protocol === "https:" ? "wss:" : "ws:";
    const sock = new WebSocket(`${proto}//${location.host}/ws?${q}`);
    sock.binaryType = "arraybuffer";
    ws = sock;
    let welcomed = false;
    let terminal = false;

    sock.onmessage = (ev) => {
      if (typeof ev.data !== "string") return;
      let msg;
      try {
        msg = JSON.parse(ev.data);
      } catch {
        return;
      }
      switch (msg.type) {
        case "welcome":
          welcomed = true;
          connected = true;
          retryDelay = 1000;
          resume = msg.resume;
          session.set("pta.resume", resume);
          pin = null;
          setSlot(msg.slot);
          {
            // (v0.5.5) O controle abre direto no modo que o PC usou (D-Input se o XInput está cheio).
            const full = applyHostMode(msg, true);
            setWarning(
              msg.padError ? `O PC não conseguiu criar o controle virtual: ${msg.padError}` : full ? XINPUT_FULL_TEXT : null,
            );
          }
          showPad();
          dirty = true;
          vibrate(30);
          break;
        case "slot":
          setSlot(msg.slot);
          vibrate([20, 40, 20]);
          break;
        case "mode": {
          // (v0.5.5) Com `reason`, o PC trocou o modo: "xinputFull" (foi para D-Input) ou
          // "xinputRestored" (abriu vaga e voltou ao XInput pedido).
          const full = applyHostMode(msg, false);
          if (full) vibrate([20, 40, 20]);
          setWarning(
            msg.padError ? `O PC não conseguiu trocar o tipo de controle: ${msg.padError}` : full ? XINPUT_FULL_TEXT : null,
          );
          break;
        }
        case "kicked":
          terminal = true;
          resume = null;
          session.del("pta.resume");
          showStatus("Desconectado", msg.reason, true);
          break;
        case "error":
          terminal = true;
          handleError(msg, used);
          break;
      }
    };

    sock.onclose = () => {
      if (ws !== sock) return;
      ws = null;
      connected = false;
      setSlot(null);
      if (terminal) return;
      if (welcomed || !$("pad").hidden) {
        setWarning("Conexão com o PC perdida. Reconectando…");
      } else {
        showStatus("Conectando…", "Não foi possível falar com o PC. Tentando de novo…", false);
      }
      retryTimer = setTimeout(connect, retryDelay);
      retryDelay = Math.min(retryDelay * 2, MAX_RETRY_MS);
    };
  }

  function handleError(msg, used) {
    if (msg.code === "bad-credential") {
      if (used === "resume") {
        // A chave de retomada não vale mais; tenta o QR Code ou o código.
        resume = null;
        session.del("pta.resume");
        if (token || pin) {
          setTimeout(connect, 0);
          return;
        }
      } else if (used === "token") {
        token = null;
        session.del("pta.token");
      } else {
        pin = null;
      }
      showJoin(msg.message);
      return;
    }
    showStatus(msg.code === "full" ? "Sala cheia" : "Não foi possível conectar", msg.message, true);
  }

  $("status-retry").addEventListener("click", () => {
    if (!hasCredential()) return showJoin();
    showStatus("Conectando…", "", false);
    connect();
  });

  $("join-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const value = $("pin").value.trim();
    if (!/^\d{6}$/.test(value)) {
      $("join-error").textContent = "O código tem 6 números.";
      return;
    }
    const name = $("name").value.trim();
    if (name) local.set("pta.name", name);
    pin = value;
    showStatus("Conectando…", "", false);
    connect();
  });

  function sendIfNeeded(now) {
    if (!connected || !ws || ws.readyState !== WebSocket.OPEN) return;
    if (!dirty && now - lastSent < HEARTBEAT_MS) return;
    // Limite de envio: mudanças mais rápidas ficam para o próximo quadro (o
    // estado mais recente é o que sai, nada se perde).
    if (now - lastSent < MIN_SEND_INTERVAL_MS) return;
    if (ws.bufferedAmount > 256) return; // rede lenta: não acumula estados velhos
    ws.send(encode());
    dirty = false;
    lastSent = now;
  }

  // ---------------------------------------------------------------- toque
  const touch = $("touch");
  const pointers = new Map(); // pointerId -> { kind, el, dirs | stick }
  const sticks = { left: { x: 0, y: 0 }, right: { x: 0, y: 0 } };

  function controlAt(x, y) {
    const el = document.elementFromPoint(x, y);
    return el ? el.closest("[data-btn],[data-trigger],[data-dpad],[data-stick]") : null;
  }

  /** Direções do D-Pad sob o dedo (nomes lógicos; diagonais têm duas). */
  function dpadDirs(el, e) {
    const r = el.getBoundingClientRect();
    const dx = (e.clientX - (r.left + r.width / 2)) / (r.width / 2);
    const dy = (e.clientY - (r.top + r.height / 2)) / (r.height / 2);
    if (Math.hypot(dx, dy) < 0.25) return [];
    // 8 setores de 45°, começando à direita e girando no sentido horário.
    const sector = (Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) + 8) % 8;
    return [
      ["DPAD_RIGHT"],
      ["DPAD_RIGHT", "DPAD_DOWN"],
      ["DPAD_DOWN"],
      ["DPAD_DOWN", "DPAD_LEFT"],
      ["DPAD_LEFT"],
      ["DPAD_LEFT", "DPAD_UP"],
      ["DPAD_UP"],
      ["DPAD_UP", "DPAD_RIGHT"],
    ][sector];
  }

  function updateStick(p, e) {
    const r = p.el.getBoundingClientRect();
    const radius = r.width / 2;
    const dx = e.clientX - (r.left + radius);
    const dy = e.clientY - (r.top + radius);
    const len = Math.hypot(dx, dy);
    const travel = radius * 0.7;
    let mag = Math.min(len / travel, 1);
    mag = mag < STICK_DEADZONE ? 0 : (mag - STICK_DEADZONE) / (1 - STICK_DEADZONE);
    const nx = len ? (dx / len) * mag : 0;
    const ny = len ? (dy / len) * mag : 0;
    sticks[p.stick] = { x: nx, y: -ny };
    p.el.firstElementChild.style.transform = `translate(${nx * travel}px, ${ny * travel}px)`;
  }

  function resetStick(p) {
    sticks[p.stick] = { x: 0, y: 0 };
    p.el.firstElementChild.style.transform = "";
  }

  const dpadParts = [
    [touch.querySelector(".dpad__up"), "DPAD_UP"],
    [touch.querySelector(".dpad__down"), "DPAD_DOWN"],
    [touch.querySelector(".dpad__left"), "DPAD_LEFT"],
    [touch.querySelector(".dpad__right"), "DPAD_RIGHT"],
  ];

  /**
   * Só mexe no DOM quando o estado muda. `classList.add/remove/toggle` regravam
   * o atributo `class` mesmo sem mudança, e isso acontecia a cada movimento do
   * dedo, forçando o navegador a recalcular o estilo sem necessidade.
   */
  function setDown(el, on) {
    if (el.classList.contains("is-down") !== on) el.classList.toggle("is-down", on);
  }

  function applyTouch() {
    if (physicalIndex !== null) return;
    const logical = emptyLogical();
    const down = new Set();
    for (const p of pointers.values()) {
      if (p.kind !== "press" || !p.el) continue;
      const { btn, trigger } = p.el.dataset;
      if (btn && BTN[btn]) logical.buttons[btn] = true;
      if (trigger === "lt") logical.LT = 1;
      if (trigger === "rt") logical.RT = 1;
      if (p.el.hasAttribute("data-dpad")) for (const d of p.dirs) logical.buttons[d] = true;
      else down.add(p.el);
    }
    logical.LX = sticks.left.x;
    logical.LY = sticks.left.y;
    logical.RX = sticks.right.x;
    logical.RY = sticks.right.y;

    for (const el of touch.querySelectorAll(".is-down")) {
      if (!down.has(el) && !el.parentElement.hasAttribute("data-dpad")) setDown(el, false);
    }
    for (const el of down) setDown(el, true);
    for (const [el, name] of dpadParts) setDown(el, logical.buttons[name] === true);

    const before = state.buttons;
    const triggersBefore = [state.lt, state.rt];
    commit(logical);
    // Resposta tátil a cada botão novo pressionado.
    const pressedNow =
      (state.buttons & ~before) !== 0 || (state.lt && !triggersBefore[0]) || (state.rt && !triggersBefore[1]);
    if (pressedNow) vibrate(12);
  }

  function assign(p, el, e) {
    p.el = el;
    if (el && el.dataset.stick) {
      p.kind = "stick";
      p.stick = el.dataset.stick;
      updateStick(p, e);
    } else {
      p.kind = "press";
      p.dirs = el && el.hasAttribute("data-dpad") ? dpadDirs(el, e) : [];
    }
  }

  touch.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    if (!triedFullscreen) {
      triedFullscreen = true;
      enterFullscreen();
    }
    const el = controlAt(e.clientX, e.clientY);
    if (!el) return;
    const p = {};
    assign(p, el, e);
    pointers.set(e.pointerId, p);
    applyTouch();
  });

  touch.addEventListener("pointermove", (e) => {
    const p = pointers.get(e.pointerId);
    if (!p) return;
    e.preventDefault();
    if (p.kind === "stick") {
      updateStick(p, e);
    } else {
      const el = controlAt(e.clientX, e.clientY);
      if (el && el !== p.el && !el.dataset.stick) {
        // Arrastar o dedo para outro botão troca o botão pressionado (bom para jogos de luta).
        assign(p, el, e);
      } else if (el && el === p.el && el.hasAttribute("data-dpad")) {
        p.dirs = dpadDirs(el, e);
      }
      // Dedo fora de qualquer controle (vão entre botões, canto arredondado,
      // borda): o botão continua pressionado até o dedo sair da tela ou entrar
      // em outro botão. Soltar aqui fazia o botão piscar com o dedo parado
      // perto da borda.
    }
    applyTouch();
  });

  function endPointer(e) {
    const p = pointers.get(e.pointerId);
    if (!p) return;
    if (p.kind === "stick") resetStick(p);
    pointers.delete(e.pointerId);
    applyTouch();
  }
  touch.addEventListener("pointerup", endPointer);
  touch.addEventListener("pointercancel", endPointer);
  touch.addEventListener("lostpointercapture", endPointer);

  function releaseAllTouch() {
    for (const p of pointers.values()) if (p.kind === "stick") resetStick(p);
    pointers.clear();
    for (const el of touch.querySelectorAll(".is-down")) setDown(el, false);
  }

  document.addEventListener("contextmenu", (e) => e.preventDefault());

  // ---------------------------------------------------------------- manete física
  const gamepadSupported = typeof navigator.getGamepads === "function";
  let physicalIndex = null;

  $("gamepad-hint").textContent = gamepadSupported
    ? "Tem uma manete? Conecte por Bluetooth ou USB e aperte um botão nela."
    : "Este navegador não libera manetes físicas nesta página. Use os botões da tela.";

  /** Todas as manetes conectadas (algumas aparecem como dois dispositivos). */
  function connectedPads() {
    let pads;
    try {
      pads = navigator.getGamepads();
    } catch {
      return []; // bloqueado por política do navegador
    }
    if (!pads) return [];
    return Array.from(pads).filter((gp) => gp && gp.connected).slice(0, 4);
  }

  function findGamepad() {
    const pads = connectedPads();
    return pads.find((gp) => gp.index === physicalIndex) || pads[0] || null;
  }

  // ---------------------------------------------------------------- diagnóstico ao vivo
  //
  // Mostra os índices crus que o navegador entrega (b0..bN, a0..aN), de todas
  // as manetes conectadas. Serve para descobrir o que um controle como o
  // AceGamer envia de verdade: se um botão não aparece aqui, ele não chega ao
  // navegador (o sistema ou o próprio navegador o consumiu).

  const DIAG_INTERVAL_MS = 100;
  const diagBaselines = new Map(); // gamepad.index -> createBaseline()
  let lastDiagAt = 0;
  const lastDiagText = new Map();

  const sign = (v) => (v >= 0 ? "+" : "") + v.toFixed(2);

  function formatActivity(act) {
    const buttons = act.buttons.map((b) => (b.pressed || b.value >= 0.99 ? `b${b.i}` : b.touched ? `b${b.i}(toque)` : `b${b.i}=${b.value.toFixed(2)}`));
    const axes = act.axes.map((a) => `a${a.j}=${sign(a.value)}`);
    const parts = [];
    parts.push(buttons.length ? `Botões: ${buttons.join(" ")}` : "Botões: nenhum");
    parts.push(axes.length ? `Eixos: ${axes.join(" ")}` : "Eixos: nenhum");
    if (act.noisy.length) parts.push(`Sensores ignorados: ${act.noisy.map((j) => `a${j}`).join(" ")}`);
    return parts.join(" · ");
  }

  function setDiag(id, text) {
    if (lastDiagText.get(id) === text) return;
    lastDiagText.set(id, text);
    $(id).textContent = text;
  }

  function updateDiagnostics(now) {
    if (now - lastDiagAt < DIAG_INTERVAL_MS) return;
    lastDiagAt = now;
    const pads = connectedPads();
    for (const key of [...diagBaselines.keys()]) if (!pads.some((p) => p.index === key)) diagBaselines.delete(key);
    const lines = [];
    let main = "";
    for (const gp of pads) {
      const snap = Pad.snapshot(gp);
      let base = diagBaselines.get(gp.index);
      if (!base) diagBaselines.set(gp.index, (base = Pad.createBaseline()));
      const text = base.ready() ? formatActivity(Pad.describeActivity(base.result(), snap)) : "medindo repouso… não toque na manete";
      const header = `${snap.buttons.length} botões, ${snap.axes.length} eixos`;
      if (gp.index === physicalIndex) main = `${header} · ${text}`;
      else lines.push(`Outra manete [${gp.index}] ${Pad.sanitizeId(gp.id)}: ${text}`);
    }
    setDiag("gp-diag", main);
    setDiag("cal-diag", main);
    setDiag("gp-other", lines.join("\n"));
  }

  /** Alimenta as medições de repouso do diagnóstico (uma leitura por quadro). */
  function feedDiagnostics() {
    for (const gp of connectedPads()) {
      const base = diagBaselines.get(gp.index);
      if (base && !base.ready()) base.feed(Pad.snapshot(gp));
    }
  }

  // Escolhas por manete (gamepad.id): perfil embutido ou calibração própria.
  const savedPads = Pad.parseSaved(local.get(GAMEPADS_KEY));
  let padKey = null; // gamepad.id saneado
  let padChoice = null; // { profile, source }
  let padReader = null;
  let lastLive = "";

  function savePads() {
    local.set(GAMEPADS_KEY, Pad.serializeSaved(savedPads));
  }

  // Nome de cada botão lógico como aparece na tela, no layout atual.
  const LABEL = {
    A: ["A", "✕"], B: ["B", "○"], X: ["X", "□"], Y: ["Y", "△"],
    LB: ["LB", "L1"], RB: ["RB", "R1"], LT: ["LT", "L2"], RT: ["RT", "R2"],
    SELECT: ["Select"], START: ["Start"], HOME: ["Home"], LS: ["L3"], RS: ["R3"],
    DPAD_UP: ["D-Pad ↑"], DPAD_DOWN: ["D-Pad ↓"], DPAD_LEFT: ["D-Pad ←"], DPAD_RIGHT: ["D-Pad →"],
    LX: ["analógico esquerdo (lados)"], LY: ["analógico esquerdo (cima/baixo)"],
    RX: ["analógico direito (lados)"], RY: ["analógico direito (cima/baixo)"],
  };
  const labelOf = (name) => {
    const l = LABEL[name] || [name];
    return mode === "dinput" && l[1] ? l[1] : l[0];
  };

  function usePadProfile(gp) {
    padKey = Pad.sanitizeId(gp.id);
    padChoice = Pad.chooseProfile(gp, savedPads);
    padReader = Pad.createReader(padChoice.profile);
    renderPadPanel(gp);
  }

  function renderPadPanel(gp) {
    // Tudo com textContent: o nome vem do aparelho e não é confiável.
    const mapping = gp.mapping === "standard" ? "padrão" : "não padrão";
    $("physical-name").textContent = `${padKey} (mapeamento ${mapping})`;
    const select = $("gp-profile");
    select.replaceChildren();
    const auto = Pad.chooseProfile(gp, null).profile;
    const add = (value, text) => {
      const o = document.createElement("option");
      o.value = value;
      o.textContent = text;
      select.append(o);
    };
    add("auto", `Automático: ${auto.name}`);
    for (const p of Pad.BUILTIN) add(p.id, p.name);
    const entry = savedPads.get(padKey);
    if (entry && entry.custom) add("custom", "Calibração salva");
    select.value = entry ? entry.selected : "auto";
    $("gp-profile-note").textContent = padChoice.profile.note || "Mapeamento calibrado neste celular.";
    $("gp-reset").hidden = !entry;
  }

  $("gp-profile").addEventListener("change", (e) => {
    const value = e.target.value;
    const entry = savedPads.get(padKey);
    if (value === "auto") {
      // Mantém a calibração guardada (dá para voltar a ela pela lista).
      if (entry && entry.custom) savedPads.set(padKey, { selected: "auto", custom: entry.custom });
      else savedPads.delete(padKey);
    } else if (value === "custom" && entry && entry.custom) {
      savedPads.set(padKey, { selected: "custom", custom: entry.custom });
    } else if (Pad.BUILTIN_BY_ID[value]) {
      savedPads.delete(padKey); // reinsere no fim (mais recente)
      savedPads.set(padKey, entry && entry.custom ? { selected: value, custom: entry.custom } : { selected: value });
    }
    savePads();
    const gp = findGamepad();
    if (gp) usePadProfile(gp);
  });

  $("gp-reset").addEventListener("click", () => {
    savedPads.delete(padKey);
    savePads();
    const gp = findGamepad();
    if (gp) usePadProfile(gp);
  });

  function enterPhysical(gp) {
    physicalIndex = gp.index;
    releaseAllTouch();
    touch.hidden = true;
    $("gamepad-hint").hidden = true;
    $("physical").hidden = false;
    $("mode").textContent = "Manete física";
    usePadProfile(gp);
    dirty = true;
    vibrate([30, 60, 30]);
  }

  function exitPhysical() {
    stopCalibration();
    physicalIndex = null;
    padReader = null;
    touch.hidden = false;
    $("gamepad-hint").hidden = false;
    $("physical").hidden = true;
    $("mode").textContent = "Toque";
    setState(neutral());
    dirty = true;
    vibrate(30);
  }

  function readGamepad(gp) {
    if (calibration) {
      // Calibrando: nada vai para o jogo.
      commit(emptyLogical());
      calibrationTick(gp);
      return;
    }
    if (!padReader || Pad.sanitizeId(gp.id) !== padKey) usePadProfile(gp);
    const logical = padReader.read(gp);
    commit(logical);
    // Mostra o que está apertado: ajuda a conferir o mapeamento.
    const live = Object.keys(logical.buttons).filter((k) => logical.buttons[k]).map(labelOf);
    if (logical.LT > 0) live.push(labelOf("LT"));
    if (logical.RT > 0) live.push(labelOf("RT"));
    const text = live.length ? `Apertado agora: ${live.join(", ")}` : "Aperte um botão para conferir.";
    if (text !== lastLive) $("gp-live").textContent = lastLive = text;
  }

  function pollGamepad() {
    if (!gamepadSupported) return;
    const gp = findGamepad();
    if (gp && physicalIndex === null) enterPhysical(gp);
    else if (!gp && physicalIndex !== null) exitPhysical();
    if (!gp) return;
    readGamepad(gp);
    feedDiagnostics();
    updateDiagnostics(performance.now());
  }

  // ---------------------------------------------------------------- calibração
  //
  // O usuário aperta, na manete, o botão que deve fazer o papel de cada botão
  // da tela. O resultado vira um perfil salvo para este gamepad.id.

  const FACE_HINT = { A: "o de baixo", B: "o da direita", X: "o da esquerda", Y: "o de cima" };
  // Gatilhos traseiros: o nome muda com a marca (LT/RT, L2/R2, ZL/ZR).
  const TRIGGER_STEPS = [
    { kind: "button", target: "LT", trigger: true, side: "ESQUERDO", alias: "ZL" },
    { kind: "button", target: "RT", trigger: true, side: "DIREITO", alias: "ZR" },
  ];
  const CAL_STEPS = [
    ..."A B X Y LB RB".split(" ").map((t) => ({ kind: "button", target: t })),
    ...TRIGGER_STEPS,
    ..."SELECT START HOME LS RS DPAD_UP DPAD_DOWN DPAD_LEFT DPAD_RIGHT".split(" ").map((t) => ({ kind: "button", target: t })),
    { kind: "stick", target: "LX", text: "Empurre o analógico ESQUERDO para a DIREITA e solte." },
    { kind: "stick", target: "LY", text: "Empurre o analógico ESQUERDO para CIMA e solte." },
    { kind: "stick", target: "RX", text: "Empurre o analógico DIREITO para a DIREITA e solte." },
    { kind: "stick", target: "RY", text: "Empurre o analógico DIREITO para CIMA e solte." },
  ];

  let calibration = null;

  function startCalibration(steps) {
    const gp = findGamepad();
    if (!gp || !padChoice) return;
    calibration = {
      steps,
      // Primeiro mede o repouso (e acha sensores e botões presos); depois captura.
      baseline: Pad.createBaseline(),
      capture: null,
      // Passos pulados mantêm o que o perfil em uso já fazia.
      baseProfile: padChoice.profile,
      step: 0,
      used: [],
      result: { buttons: {}, triggers: {}, sticks: {} },
    };
    $("calibration").hidden = false;
    renderCalibration(MEASURING);
  }

  const MEASURING = "Medindo o repouso… não toque na manete.";

  function stopCalibration() {
    calibration = null;
    $("calibration").hidden = true;
  }

  function stepText(s) {
    if (s.text) return s.text;
    if (s.trigger) {
      return `Aperte e solte o gatilho traseiro ${s.side} da manete (${labelOf(s.target)} / ${s.alias}).`;
    }
    const where = FACE_HINT[s.target] ? ` (${FACE_HINT[s.target]} no losango)` : "";
    return `Aperte na manete o botão que deve ser ${labelOf(s.target)}${where}.`;
  }

  function renderCalibration(message) {
    const { steps, step } = calibration;
    $("cal-step").textContent = stepText(steps[step]);
    $("cal-progress").textContent = `Passo ${step + 1} de ${steps.length}. Botão que não existe na manete: toque em Pular.`;
    $("cal-msg").textContent = message;
  }

  function nextCalibrationStep(message) {
    calibration.step += 1;
    if (calibration.step < calibration.steps.length) return renderCalibration(message);
    finishCalibration();
  }

  function finishCalibration() {
    const { baseProfile, result } = calibration;
    const nothing = !Object.keys(result.buttons).length && !Object.keys(result.triggers).length && !Object.keys(result.sticks).length;
    stopCalibration();
    if (nothing) return; // tudo pulado: nada a salvar
    const profile = Pad.mergeProfile(baseProfile, result);
    if (!profile) return;
    savedPads.delete(padKey);
    savedPads.set(padKey, { selected: "custom", custom: profile });
    savePads();
    const gp = findGamepad();
    if (gp) usePadProfile(gp);
    vibrate([40, 60, 40]);
  }

  function calibrationTick(gp) {
    const cal = calibration;
    const snap = Pad.snapshot(gp);
    if (!cal.capture) {
      if (!cal.baseline.feed(snap)) return;
      cal.capture = Pad.createCapture(cal.baseline.result());
      $("cal-msg").textContent = "";
      return;
    }
    const s = cal.steps[cal.step];
    const { state, binding: found, rejected } = cal.capture.feed(snap, s.kind);
    // Só aceita depois de soltar: é aí que se sabe o repouso de um gatilho em eixo.
    if (rejected) {
      $("cal-msg").textContent = "Movimento pequeno demais. Aperte até o fim e solte.";
      return;
    }
    if (!found) {
      if (state === "holding" && $("cal-msg").textContent !== "Agora solte.") $("cal-msg").textContent = "Agora solte.";
      return;
    }
    const usedBy = cal.used.find((u) => Pad.sameBinding(u.binding, found));
    if (usedBy) {
      return renderCalibration(`Esse já está em ${labelOf(usedBy.target)}. Aperte outro ou toque em Pular.`);
    }
    if (s.kind === "stick") {
      // Direita e para cima são positivos no estado lógico.
      cal.result.sticks[s.target] = { a: found.a, inv: found.dir === -1 };
      cal.used.push({ target: s.target, binding: { a: found.a, dir: 1, rest: 0 } }, { target: s.target, binding: { a: found.a, dir: -1, rest: 0 } });
    } else {
      (s.trigger ? cal.result.triggers : cal.result.buttons)[s.target] = [found];
      cal.used.push({ target: s.target, binding: found });
    }
    vibrate(25);
    nextCalibrationStep("");
  }

  $("gp-calibrate").addEventListener("click", () => startCalibration(CAL_STEPS));
  $("gp-calibrate-triggers").addEventListener("click", () => startCalibration(TRIGGER_STEPS));
  $("cal-skip").addEventListener("click", () => calibration && nextCalibrationStep(""));
  $("cal-cancel").addEventListener("click", stopCalibration);

  window.addEventListener("gamepadconnected", pollGamepad);
  window.addEventListener("gamepaddisconnected", pollGamepad);

  // ---------------------------------------------------------------- laço principal
  function frame(now) {
    pollGamepad();
    sendIfNeeded(now);
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
  // Garante o "estou vivo" mesmo se o navegador desacelerar o requestAnimationFrame.
  setInterval(() => sendIfNeeded(performance.now()), HEARTBEAT_MS);

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      // App em segundo plano: solta tudo para nenhum botão ficar preso no jogo.
      releaseAllTouch();
      setState(neutral());
      sendIfNeeded(performance.now());
    } else {
      requestWakeLock();
      if (!ws && hasCredential() && !$("pad").hidden) connect();
    }
  });

  // ---------------------------------------------------------------- início
  if (hasCredential()) {
    showStatus("Conectando…", "", false);
    connect();
  } else {
    showJoin();
  }
})();
