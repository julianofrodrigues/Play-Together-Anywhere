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
  const STICK_DEADZONE = 0.08;
  const MAX_RETRY_MS = 8000;

  // Botões do mapeamento "standard" da Gamepad API -> bits do protocolo.
  const STANDARD_BUTTONS = [
    [0, BTN.A],
    [1, BTN.B],
    [2, BTN.X],
    [3, BTN.Y],
    [4, BTN.LB],
    [5, BTN.RB],
    [8, BTN.SELECT],
    [9, BTN.START],
    [10, BTN.LS],
    [11, BTN.RS],
    [12, BTN.DPAD_UP],
    [13, BTN.DPAD_DOWN],
    [14, BTN.DPAD_LEFT],
    [15, BTN.DPAD_RIGHT],
    [16, BTN.HOME],
  ];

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

  const toI16 = (v) => Math.max(-32768, Math.min(32767, Math.round(v * 32767)));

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
  let mode = pick(local.get("pta.mode"), MODES);
  const layoutBtn = $("btn-layout");

  // Os textos de cada layout estão no HTML (.for-xbox / .for-ps); o CSS
  // mostra os do layout ativo.
  function applyMode() {
    document.documentElement.dataset.layout = mode === "dinput" ? "playstation" : "xbox";
    layoutBtn.textContent = mode === "dinput" ? "🎮 D-Input (PS)" : "🎮 XInput (Xbox)";
  }

  layoutBtn.addEventListener("click", () => {
    mode = mode === "dinput" ? "xinput" : "dinput";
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
    const q = new URLSearchParams({ cid: clientId, name: myName(), mode });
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
          setWarning(msg.padError ? `O PC não conseguiu criar o controle virtual: ${msg.padError}` : null);
          showPad();
          dirty = true;
          vibrate(30);
          break;
        case "slot":
          setSlot(msg.slot);
          vibrate([20, 40, 20]);
          break;
        case "mode":
          setWarning(msg.padError ? `O PC não conseguiu trocar o tipo de controle: ${msg.padError}` : null);
          break;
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
    if (ws.bufferedAmount > 256) return; // rede lenta: não acumula estados velhos
    ws.send(encode());
    dirty = false;
    lastSent = now;
  }

  // ---------------------------------------------------------------- toque
  const touch = $("touch");
  const pointers = new Map(); // pointerId -> { kind, el, mask }
  const sticks = { left: { x: 0, y: 0 }, right: { x: 0, y: 0 } };
  let touchButtons = 0;

  function controlAt(x, y) {
    const el = document.elementFromPoint(x, y);
    return el ? el.closest("[data-btn],[data-trigger],[data-dpad],[data-stick]") : null;
  }

  function dpadMask(el, e) {
    const r = el.getBoundingClientRect();
    const dx = (e.clientX - (r.left + r.width / 2)) / (r.width / 2);
    const dy = (e.clientY - (r.top + r.height / 2)) / (r.height / 2);
    if (Math.hypot(dx, dy) < 0.25) return 0;
    // 8 setores de 45°, começando à direita e girando no sentido horário.
    const sector = (Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) + 8) % 8;
    return [
      BTN.DPAD_RIGHT,
      BTN.DPAD_RIGHT | BTN.DPAD_DOWN,
      BTN.DPAD_DOWN,
      BTN.DPAD_DOWN | BTN.DPAD_LEFT,
      BTN.DPAD_LEFT,
      BTN.DPAD_LEFT | BTN.DPAD_UP,
      BTN.DPAD_UP,
      BTN.DPAD_UP | BTN.DPAD_RIGHT,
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
    [touch.querySelector(".dpad__up"), BTN.DPAD_UP],
    [touch.querySelector(".dpad__down"), BTN.DPAD_DOWN],
    [touch.querySelector(".dpad__left"), BTN.DPAD_LEFT],
    [touch.querySelector(".dpad__right"), BTN.DPAD_RIGHT],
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
    let buttons = 0;
    let lt = 0;
    let rt = 0;
    const down = new Set();
    for (const p of pointers.values()) {
      if (p.kind !== "press" || !p.el) continue;
      const { btn, trigger } = p.el.dataset;
      if (btn) buttons |= BTN[btn];
      if (trigger === "lt") lt = 255;
      if (trigger === "rt") rt = 255;
      if (p.el.hasAttribute("data-dpad")) buttons |= p.mask;
      else down.add(p.el);
    }

    for (const el of touch.querySelectorAll(".is-down")) {
      if (!down.has(el) && !el.parentElement.hasAttribute("data-dpad")) setDown(el, false);
    }
    for (const el of down) setDown(el, true);
    for (const [el, bit] of dpadParts) setDown(el, (buttons & bit) !== 0);

    // Resposta tátil a cada botão novo pressionado.
    const pressedNow = (buttons & ~touchButtons) !== 0 || (lt && !state.lt) || (rt && !state.rt);
    if (pressedNow) vibrate(12);
    touchButtons = buttons;

    setState({
      buttons,
      lt,
      rt,
      lx: toI16(sticks.left.x),
      ly: toI16(sticks.left.y),
      rx: toI16(sticks.right.x),
      ry: toI16(sticks.right.y),
    });
  }

  function assign(p, el, e) {
    p.el = el;
    if (el && el.dataset.stick) {
      p.kind = "stick";
      p.stick = el.dataset.stick;
      updateStick(p, e);
    } else {
      p.kind = "press";
      p.mask = el && el.hasAttribute("data-dpad") ? dpadMask(el, e) : 0;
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
        p.mask = dpadMask(el, e);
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
    touchButtons = 0;
    for (const el of touch.querySelectorAll(".is-down")) setDown(el, false);
  }

  document.addEventListener("contextmenu", (e) => e.preventDefault());

  // ---------------------------------------------------------------- manete física
  const gamepadSupported = typeof navigator.getGamepads === "function";
  let physicalIndex = null;

  $("gamepad-hint").textContent = gamepadSupported
    ? "Tem uma manete? Conecte por Bluetooth ou USB e aperte um botão nela."
    : "Este navegador não libera manetes físicas nesta página. Use os botões da tela.";

  function findGamepad() {
    let pads;
    try {
      pads = navigator.getGamepads();
    } catch {
      return null; // bloqueado por política do navegador
    }
    if (!pads) return null;
    if (physicalIndex !== null && pads[physicalIndex] && pads[physicalIndex].connected) return pads[physicalIndex];
    for (const gp of pads) if (gp && gp.connected) return gp;
    return null;
  }

  function enterPhysical(gp) {
    physicalIndex = gp.index;
    releaseAllTouch();
    touch.hidden = true;
    $("gamepad-hint").hidden = true;
    $("physical").hidden = false;
    const note = gp.mapping === "standard" ? "" : " (mapeamento não padrão: alguns botões podem ficar trocados)";
    $("physical-name").textContent = gp.id + note;
    $("mode").textContent = "Manete física";
    dirty = true;
    vibrate([30, 60, 30]);
  }

  function exitPhysical() {
    physicalIndex = null;
    touch.hidden = false;
    $("gamepad-hint").hidden = false;
    $("physical").hidden = true;
    $("mode").textContent = "Toque";
    setState(neutral());
    dirty = true;
    vibrate(30);
  }

  function readGamepad(gp) {
    const b = gp.buttons;
    const pressed = (i) => Boolean(b[i] && (b[i].pressed || b[i].value > 0.5));
    let buttons = 0;
    for (const [i, bit] of STANDARD_BUTTONS) if (pressed(i)) buttons |= bit;
    const trig = (i) => Math.round(Math.max(0, Math.min(1, b[i] ? b[i].value : 0)) * 255);
    const ax = (i) => gp.axes[i] || 0;
    setState({
      buttons,
      lt: trig(6),
      rt: trig(7),
      lx: toI16(ax(0)),
      ly: toI16(-ax(1)),
      rx: toI16(ax(2)),
      ry: toI16(-ax(3)),
    });
  }

  function pollGamepad() {
    if (!gamepadSupported) return;
    const gp = findGamepad();
    if (gp && physicalIndex === null) enterPhysical(gp);
    else if (!gp && physicalIndex !== null) exitPhysical();
    if (gp) readGamepad(gp);
  }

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
