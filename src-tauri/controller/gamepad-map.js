// Normalização de manetes físicas (Gamepad API) para o estado lógico do
// controle: os mesmos nomes de botão da tela (A, B, LB, DPAD_UP...).
//
// Módulo puro: não toca no DOM, na rede nem no armazenamento. O controller.js
// usa `PtaGamepad` e é ele quem salva os perfis. Os testes em
// tests/gamepad-map.test.mjs carregam este arquivo direto no Node.
//
// Por que perfis: muitos controles Bluetooth não seguem o layout W3C
// "standard". No Chrome do Android, `mapping` vem "standard" mesmo quando os
// índices estão trocados. Por isso um perfil pode valer qualquer que seja o
// `mapping`, e a calibração pelo usuário é a resposta final para qualquer
// controle.
"use strict";

(function (root) {
  // ------------------------------------------------------------------ nomes

  /** Botões digitais. São os nomes de BTN no controller.js e de data-btn na tela. */
  const LOGICAL_BUTTONS = Object.freeze([
    "A", "B", "X", "Y", "LB", "RB", "SELECT", "START", "LS", "RS", "HOME",
    "DPAD_UP", "DPAD_DOWN", "DPAD_LEFT", "DPAD_RIGHT",
  ]);
  /** Gatilhos analógicos (0 a 1). */
  const TRIGGERS = Object.freeze(["LT", "RT"]);
  /** Eixos dos analógicos (-1 a 1). Y positivo = para cima, como no toque. */
  const STICK_AXES = Object.freeze(["LX", "LY", "RX", "RY"]);
  const HAT_DIRS = Object.freeze(["up", "down", "left", "right"]);

  // ------------------------------------------------------------------ limites

  const MAX_BUTTON_INDEX = 31;
  // Com sensores (giroscópio, acelerômetro), o Chrome do Android pode expor
  // mais de 16 eixos; um gatilho pode vir depois deles.
  const MAX_AXIS_INDEX = 31;
  const MAX_BINDINGS_PER_CONTROL = 3;
  const MAX_ID_LENGTH = 128;
  const MAX_NAME_LENGTH = 40;
  const MAX_SAVED_PROFILES = 8;
  const MAX_SAVED_JSON = 16 * 1024;

  /** Botão ou eixo-como-botão: aperta a partir de 0,5 e só solta abaixo de 0,3 (sem "tremor"). */
  const PRESS_AT = 0.5;
  const RELEASE_AT = 0.3;
  /** Zona morta radial dos analógicos. */
  const STICK_DEADZONE = 0.12;
  /** Abaixo disto o gatilho conta como solto (ruído do sensor). */
  const TRIGGER_DEADZONE = 0.05;
  /** Eixo que repousa em -1 (gatilho) só vale depois de ser visto perto do repouso. */
  const ARM_TOLERANCE = 0.15;

  // ------------------------------------------------------------------ números

  const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);
  /** Só números finitos contam; texto, NaN e Infinity viram 0. */
  const finite = (x) => (typeof x === "number" && Number.isFinite(x) ? x : 0);
  const isIndex = (v, max) => Number.isInteger(v) && v >= 0 && v <= max;

  /** Valor de um botão da Gamepad API, sempre em [0, 1]. */
  function buttonValue(gp, i) {
    const list = gp && gp.buttons;
    const b = list && typeof list.length === "number" && i < list.length ? list[i] : undefined;
    if (b === undefined || b === null) return 0;
    if (typeof b === "number") return clamp(finite(b), 0, 1);
    const value = clamp(finite(b.value), 0, 1);
    // Botões digitais às vezes vêm com pressed=true e value=0.
    return b.pressed === true && value === 0 ? 1 : value;
  }

  /** Flag `touched` de um botão (só `true` conta). */
  function buttonTouched(gp, i) {
    const list = gp && gp.buttons;
    const b = list && typeof list.length === "number" && i < list.length ? list[i] : undefined;
    return Boolean(b && typeof b === "object" && b.touched === true);
  }

  /** Flag `pressed` de um botão (só `true` conta). */
  function buttonPressed(gp, i) {
    const list = gp && gp.buttons;
    const b = list && typeof list.length === "number" && i < list.length ? list[i] : undefined;
    return Boolean(b && typeof b === "object" && b.pressed === true);
  }

  /** Valor cru de um eixo, limitado a [-2, 2] (o chapéu em repouso vale ~1,29). */
  function rawAxis(gp, i) {
    const list = gp && gp.axes;
    if (!list || typeof list.length !== "number" || i >= list.length) return 0;
    return clamp(finite(list[i]), -2, 2);
  }

  /**
   * Chapéu (POV) num único eixo, como o Chrome expõe em controles DirectInput:
   * -1 = cima e depois de 2/7 em 2/7 no sentido horário; fora de [-1, 1] = solto.
   */
  function decodeHat(v) {
    if (!(v >= -1.05 && v <= 1.05)) return null;
    const k = ((Math.round((v + 1) * 3.5) % 8) + 8) % 8;
    return [
      { up: true }, { up: true, right: true }, { right: true }, { down: true, right: true },
      { down: true }, { down: true, left: true }, { left: true }, { up: true, left: true },
    ][k];
  }

  // ------------------------------------------------------------------ perfis
  //
  // Formato de um vínculo (binding):
  //   { b: i }                       botão i
  //   { a: i, dir: 1|-1, rest: 0|-1 } metade de um eixo (para gatilho ou botão)
  //   { hat: i, dir: "up"|... }      direção de um chapéu num eixo
  // Analógicos: { a: i, inv: bool }. Cada controle aceita até 3 vínculos (vale o maior).

  const btn = (b) => [{ b }];
  const hat = (i, dir) => [{ hat: i, dir }];

  const STANDARD_BUTTONS = {
    A: btn(0), B: btn(1), X: btn(2), Y: btn(3), LB: btn(4), RB: btn(5),
    SELECT: btn(8), START: btn(9), LS: btn(10), RS: btn(11),
    DPAD_UP: btn(12), DPAD_DOWN: btn(13), DPAD_LEFT: btn(14), DPAD_RIGHT: btn(15), HOME: btn(16),
  };
  const STANDARD_STICKS = { LX: { a: 0, inv: false }, LY: { a: 1, inv: true }, RX: { a: 2, inv: false }, RY: { a: 3, inv: true } };

  const BUILTIN = [
    {
      id: "standard",
      name: "Padrão (W3C)",
      note: "Layout padrão do navegador: a posição física manda (o botão de baixo é A/✕).",
      buttons: STANDARD_BUTTONS,
      triggers: { LT: btn(6), RT: btn(7) },
      sticks: STANDARD_STICKS,
    },
    {
      id: "switch-layout",
      name: "Layout Switch / Ace Pocket",
      note:
        "Para manetes com os botões na posição do Nintendo Switch (A à direita, B embaixo), como a " +
        "Ace Pocket (AceGamer) no modo N-S. Troca A↔B e X↔Y para a posição física bater com a tela.",
      // Nome Bluetooth do AceGamer Pocket Controller e variações. Não confirmado em aparelho real.
      match: /ace ?gamer|ace ?pocket|pocket ace/i,
      buttons: { ...STANDARD_BUTTONS, A: btn(1), B: btn(0), X: btn(3), Y: btn(2) },
      triggers: { LT: btn(6), RT: btn(7) },
      sticks: STANDARD_STICKS,
    },
    {
      id: "android-hid",
      name: "HID genérico (Android/Linux)",
      note: "Ordem dos botões de gamepad do Linux/Android (A, B, C, X, Y, Z, L1, R1, L2, R2…).",
      buttons: {
        A: btn(0), B: btn(1), X: btn(3), Y: btn(4), LB: btn(6), RB: btn(7),
        SELECT: btn(10), START: btn(11), HOME: btn(12), LS: btn(13), RS: btn(14),
        // D-Pad como par de eixos (HAT0X/HAT0Y), normalmente os de índice 6 e 7.
        DPAD_UP: [{ a: 7, dir: -1, rest: 0 }], DPAD_DOWN: [{ a: 7, dir: 1, rest: 0 }],
        DPAD_LEFT: [{ a: 6, dir: -1, rest: 0 }], DPAD_RIGHT: [{ a: 6, dir: 1, rest: 0 }],
      },
      triggers: { LT: btn(8), RT: btn(9) },
      sticks: STANDARD_STICKS,
    },
    {
      id: "dinput",
      name: "DirectInput genérico",
      note: "Layout clássico de controles DirectInput: □ ✕ ○ △ nos botões 0 a 3 e D-Pad no chapéu.",
      buttons: {
        X: btn(0), A: btn(1), B: btn(2), Y: btn(3), LB: btn(4), RB: btn(5),
        SELECT: btn(8), START: btn(9), LS: btn(10), RS: btn(11), HOME: btn(12),
        DPAD_UP: hat(9, "up"), DPAD_DOWN: hat(9, "down"), DPAD_LEFT: hat(9, "left"), DPAD_RIGHT: hat(9, "right"),
      },
      triggers: { LT: btn(6), RT: btn(7) },
      // Eixos pela ordem de uso HID: X=0, Y=1, Z=2, Rz=5.
      sticks: { LX: { a: 0, inv: false }, LY: { a: 1, inv: true }, RX: { a: 2, inv: false }, RY: { a: 5, inv: true } },
    },
  ].map((p) => deepFreeze(validateProfile(p, { allowBuiltinFields: true })));

  const BUILTIN_BY_ID = Object.freeze(Object.fromEntries(BUILTIN.map((p) => [p.id, p])));

  function deepFreeze(o) {
    if (o && typeof o === "object") {
      for (const v of Object.values(o)) deepFreeze(v);
      Object.freeze(o);
    }
    return o;
  }

  // ------------------------------------------------------------------ validação

  function cleanText(raw, max) {
    // Sem caracteres de controle; o texto só é exibido com textContent.
    return String(raw ?? "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim().slice(0, max);
  }

  /** `gamepad.id` como chave de armazenamento: texto limpo e curto. */
  function sanitizeId(id) {
    return cleanText(id, MAX_ID_LENGTH) || "desconhecido";
  }

  function validBinding(raw) {
    if (!raw || typeof raw !== "object") return null;
    if ("b" in raw) return isIndex(raw.b, MAX_BUTTON_INDEX) ? { b: raw.b } : null;
    if ("hat" in raw) {
      return isIndex(raw.hat, MAX_AXIS_INDEX) && HAT_DIRS.includes(raw.dir) ? { hat: raw.hat, dir: raw.dir } : null;
    }
    if ("a" in raw) {
      if (!isIndex(raw.a, MAX_AXIS_INDEX) || (raw.dir !== 1 && raw.dir !== -1)) return null;
      const rest = raw.rest === -1 ? -1 : 0;
      return { a: raw.a, dir: raw.dir, rest };
    }
    return null;
  }

  function validBindings(raw) {
    if (!Array.isArray(raw)) return null;
    const out = raw.slice(0, MAX_BINDINGS_PER_CONTROL).map(validBinding).filter(Boolean);
    return out.length ? out : null;
  }

  function validStick(raw) {
    if (!raw || typeof raw !== "object" || !isIndex(raw.a, MAX_AXIS_INDEX)) return null;
    return { a: raw.a, inv: raw.inv === true };
  }

  /**
   * Valida um perfil vindo de qualquer lugar (inclusive do localStorage, que o
   * usuário ou outra página na mesma origem pode adulterar). Copia só os campos
   * conhecidos, com índices dentro dos limites. Devolve null se não sobrar nada.
   */
  function validateProfile(raw, { allowBuiltinFields = false } = {}) {
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
    const profile = {
      id: cleanText(raw.id, 40) || "custom",
      name: cleanText(raw.name, MAX_NAME_LENGTH) || "Personalizado",
      buttons: {},
      triggers: {},
      sticks: {},
    };
    if (allowBuiltinFields) {
      profile.note = cleanText(raw.note, 300);
      if (raw.match instanceof RegExp) profile.match = raw.match;
    }
    const src = (o) => (o && typeof o === "object" ? o : {});
    for (const name of LOGICAL_BUTTONS) {
      if (Object.prototype.hasOwnProperty.call(src(raw.buttons), name)) {
        const b = validBindings(raw.buttons[name]);
        if (b) profile.buttons[name] = b;
      }
    }
    for (const name of TRIGGERS) {
      if (Object.prototype.hasOwnProperty.call(src(raw.triggers), name)) {
        const b = validBindings(raw.triggers[name]);
        if (b) profile.triggers[name] = b;
      }
    }
    for (const name of STICK_AXES) {
      if (Object.prototype.hasOwnProperty.call(src(raw.sticks), name)) {
        const s = validStick(raw.sticks[name]);
        if (s) profile.sticks[name] = s;
      }
    }
    const used = Object.keys(profile.buttons).length + Object.keys(profile.triggers).length + Object.keys(profile.sticks).length;
    return used ? profile : null;
  }

  // ------------------------------------------------------------------ escolha do perfil

  /**
   * Perfil para uma manete. Ordem: escolha salva para este `gamepad.id`;
   * perfil embutido cujo nome bate com o id; "standard" se o navegador disser
   * que é padrão; senão um genérico pelo número de botões.
   * Devolve { profile, source: "salvo" | "detectado" | "padrão" | "genérico" }.
   */
  function chooseProfile(gp, saved) {
    const key = sanitizeId(gp && gp.id);
    const entry = saved && saved.get(key);
    if (entry) {
      if (entry.selected === "custom" && entry.custom) return { profile: entry.custom, source: "salvo" };
      if (Object.prototype.hasOwnProperty.call(BUILTIN_BY_ID, entry.selected)) {
        return { profile: BUILTIN_BY_ID[entry.selected], source: "salvo" };
      }
      // "auto": segue para a detecção automática.
    }
    const byName = BUILTIN.find((p) => p.match && p.match.test(key));
    if (byName) return { profile: byName, source: "detectado" };
    if (gp && gp.mapping === "standard") return { profile: BUILTIN_BY_ID.standard, source: "padrão" };
    const buttons = gp && gp.buttons && typeof gp.buttons.length === "number" ? gp.buttons.length : 0;
    return { profile: buttons >= 15 ? BUILTIN_BY_ID["android-hid"] : BUILTIN_BY_ID.dinput, source: "genérico" };
  }

  // ------------------------------------------------------------------ leitura

  /**
   * Leitor com memória de um perfil: guarda a histerese de cada vínculo e
   * quais eixos já foram vistos em repouso. Crie um novo ao trocar de perfil
   * ou de manete.
   */
  function createReader(profile) {
    const latched = new Map(); // vínculo -> apertado?
    const armed = new Set(); // eixos já vistos perto do repouso

    const keyOf = (bd) => ("b" in bd ? `b${bd.b}` : "hat" in bd ? `h${bd.hat}${bd.dir}` : `a${bd.a}${bd.dir}${bd.rest}`);

    /** Valor analógico do vínculo em [0, 1]. */
    function analog(gp, bd) {
      if ("b" in bd) return buttonValue(gp, bd.b);
      if ("hat" in bd) {
        const h = decodeHat(rawAxis(gp, bd.hat));
        return h && h[bd.dir] ? 1 : 0;
      }
      const v = clamp(rawAxis(gp, bd.a), -1, 1) * bd.dir;
      // Antes de ver o eixo em repouso, ele não conta. Evita disparo fantasma de
      // gatilhos que o navegador reporta como 0 (meio curso) até o primeiro
      // movimento, e de eixos de gatilho usados por engano como D-Pad.
      const armKey = `${bd.a}:${bd.dir}:${bd.rest}`;
      if (!armed.has(armKey)) {
        if (Math.abs(v - bd.rest) <= ARM_TOLERANCE) armed.add(armKey);
        else return 0;
      }
      return clamp((v - bd.rest) / (1 - bd.rest), 0, 1);
    }

    function digital(gp, bindings) {
      let on = false;
      for (const bd of bindings) {
        const k = keyOf(bd);
        const value = analog(gp, bd);
        // O navegador já decidiu que o botão está apertado (gatilho com curso curto, por exemplo).
        const flagged = "b" in bd && buttonPressed(gp, bd.b);
        const was = latched.get(k) === true;
        const now = flagged || (was ? value >= RELEASE_AT : value >= PRESS_AT);
        latched.set(k, now);
        on = on || now;
      }
      return on;
    }

    function trigger(gp, bindings) {
      let max = 0;
      for (const bd of bindings) max = Math.max(max, analog(gp, bd));
      return max < TRIGGER_DEADZONE ? 0 : max;
    }

    function stickPair(gp, sx, sy) {
      const x = sx ? clamp(rawAxis(gp, sx.a), -1, 1) * (sx.inv ? -1 : 1) : 0;
      const y = sy ? clamp(rawAxis(gp, sy.a), -1, 1) * (sy.inv ? -1 : 1) : 0;
      const mag = Math.hypot(x, y);
      if (mag < STICK_DEADZONE) return [0, 0];
      const scale = Math.min(1, (mag - STICK_DEADZONE) / (1 - STICK_DEADZONE)) / mag;
      return [clamp(x * scale, -1, 1), clamp(y * scale, -1, 1)];
    }

    /** Estado lógico atual: { buttons: {A: bool...}, LT, RT, LX, LY, RX, RY }. */
    function read(gp) {
      const out = { buttons: {}, LT: 0, RT: 0, LX: 0, LY: 0, RX: 0, RY: 0 };
      for (const name of LOGICAL_BUTTONS) {
        const b = profile.buttons[name];
        out.buttons[name] = b ? digital(gp, b) : false;
      }
      for (const name of TRIGGERS) {
        const b = profile.triggers[name];
        out[name] = b ? trigger(gp, b) : 0;
      }
      [out.LX, out.LY] = stickPair(gp, profile.sticks.LX, profile.sticks.LY);
      [out.RX, out.RY] = stickPair(gp, profile.sticks.RX, profile.sticks.RY);
      return out;
    }

    return { profile, read };
  }

  // ------------------------------------------------------------------ calibração

  /**
   * Foto saneada dos valores crus: valor e flags `pressed`/`touched` de cada
   * botão, e cada eixo. Lê **todos** os botões e eixos expostos pelo navegador
   * (até os limites de índice), não só os do layout padrão.
   */
  function snapshot(gp) {
    const nb = gp && gp.buttons && typeof gp.buttons.length === "number" ? Math.min(gp.buttons.length, MAX_BUTTON_INDEX + 1) : 0;
    const na = gp && gp.axes && typeof gp.axes.length === "number" ? Math.min(gp.axes.length, MAX_AXIS_INDEX + 1) : 0;
    return {
      buttons: Array.from({ length: nb }, (_, i) => buttonValue(gp, i)),
      pressed: Array.from({ length: nb }, (_, i) => buttonPressed(gp, i)),
      touched: Array.from({ length: nb }, (_, i) => buttonTouched(gp, i)),
      axes: Array.from({ length: na }, (_, i) => rawAxis(gp, i)),
    };
  }

  /** Botão ativo na configuração: `pressed`, `touched` ou valor acima disto. */
  const ACTIVE_BUTTON_AT = 0.15;
  /** Botão solto (histerese abaixo do limiar de ativo). */
  const IDLE_BUTTON_BELOW = 0.1;
  /** Eixo ativo na configuração: variação acima disto em relação ao repouso. */
  const ACTIVE_AXIS_DELTA = 0.15;
  /**
   * Para virar vínculo, um eixo precisa ter ido pelo menos até aqui. Um gatilho
   * vai bem além; um toque de leve num analógico (0,2–0,3) não vira "Select".
   */
  const ACCEPT_AXIS_DELTA = 0.4;
  /** Num passo de analógico, o empurrão precisa ser franco. */
  const ACCEPT_STICK_DELTA = 0.5;
  /** Variação máxima entre leituras para um eixo contar como parado. */
  const STABLE_DELTA = 0.05;
  /** Leituras paradas para aceitar o ponto de soltura (~70 ms a 60 Hz). */
  const RELEASE_FRAMES = 4;
  /** Leituras paradas fora do repouso para adotá-lo como novo repouso (~250 ms). */
  const ADOPT_FRAMES = 15;
  /** Amplitude em repouso acima da qual o eixo é um sensor (giroscópio, acelerômetro). */
  const NOISE_RANGE = 0.1;
  /** Leituras para medir o repouso (~0,5 s). */
  const BASELINE_FRAMES = 30;
  /** Sem conseguir ficar em repouso por ~2 s: o eixo que não para é tratado como sensor. */
  const SETTLE_TIMEOUT_FRAMES = 120;
  /** Segurando por mais de ~5 s: idem, para a captura nunca ficar presa. */
  const HOLD_TIMEOUT_FRAMES = 300;

  const isActiveButton = (cur, i) => cur.pressed[i] === true || cur.touched[i] === true || cur.buttons[i] > ACTIVE_BUTTON_AT;
  const isIdleButton = (cur, i) => cur.pressed[i] !== true && cur.touched[i] !== true && cur.buttons[i] < IDLE_BUTTON_BELOW;

  /**
   * Mede o repouso da manete durante `BASELINE_FRAMES` leituras ("não toque
   * na manete"). Resultado:
   * - rest: valor de repouso de cada eixo (média da janela);
   * - noisy: eixos que variam sozinhos (amplitude > 0,1), como giroscópio e
   *   acelerômetro, que alguns controles expõem como eixos extras. Ficam fora
   *   da captura: sem isto, um sensor que nunca para deixava a calibração
   *   inteira esperando "tudo solto" para sempre;
   * - stuck: botões já ativos em repouso. São ignorados até ficarem soltos uma vez.
   */
  function createBaseline(frames = BASELINE_FRAMES) {
    let n = 0;
    let sum = [];
    let min = [];
    let max = [];
    const stuck = new Set();
    function feed(cur) {
      if (n >= frames) return true;
      cur.axes.forEach((v, j) => {
        sum[j] = (sum[j] ?? 0) + v;
        min[j] = Math.min(min[j] ?? v, v);
        max[j] = Math.max(max[j] ?? v, v);
      });
      cur.buttons.forEach((_, i) => {
        if (isActiveButton(cur, i)) stuck.add(i);
      });
      n += 1;
      return n >= frames;
    }
    function result() {
      const rest = sum.map((s) => (n ? s / n : 0));
      const noisy = rest.map((_, j) => j).filter((j) => max[j] - min[j] > NOISE_RANGE);
      return { rest, noisy, stuck: [...stuck] };
    }
    return { feed, result, ready: () => n >= frames };
  }

  /** Repouso a partir de uma única foto (sem medir ruído). Útil em testes. */
  function baselineFrom(snap) {
    return { rest: snap.axes.slice(), noisy: [], stuck: snap.buttons.map((_, i) => i).filter((i) => isActiveButton(snap, i)) };
  }

  /**
   * O que está ativo agora, em relação ao repouso: base do painel de
   * diagnóstico. Só números e índices (nada vem do aparelho como texto).
   * { buttons: [{ i, value, pressed, touched }], axes: [{ j, value }], noisy: [j] }
   */
  function describeActivity(base, cur) {
    const noisy = new Set(base.noisy);
    const buttons = [];
    for (let i = 0; i < cur.buttons.length; i++) {
      if (isActiveButton(cur, i)) buttons.push({ i, value: cur.buttons[i], pressed: cur.pressed[i], touched: cur.touched[i] });
    }
    const axes = [];
    for (let j = 0; j < cur.axes.length; j++) {
      if (noisy.has(j)) continue;
      const r = base.rest[j] ?? 0;
      const v = cur.axes[j];
      const hatAtRest = r > 1.05;
      if (hatAtRest ? decodeHat(v) !== null : Math.abs(v - r) > ACTIVE_AXIS_DELTA) axes.push({ j, value: v });
    }
    return { buttons, axes, noisy: [...noisy] };
  }

  /**
   * Captura da calibração, com zero dinâmico por eixo. Recebe o resultado de
   * `createBaseline` (ou `baselineFrom`).
   *
   * Fases: settling (espera tudo solto) → listening (algo ficou ativo) →
   * holding (segurando; acompanha tudo) → de volta a settling ao soltar.
   *
   * - Ativo: botão com `pressed`, `touched` ou valor > 0,15; eixo com variação
   *   > 0,15 do repouso. Lê todos os índices (Select, Start, Home, gatilhos e
   *   botões extras em índices altos).
   * - Ao soltar, escolhe o controle: o botão de maior valor que acendeu (botão
   *   tem preferência, é mais confiável); senão, o eixo que mais se moveu, se
   *   tiver passado de 0,4 (0,5 num passo de analógico).
   * - Zero dinâmico: o ponto de soltura vira o repouso do eixo, e um eixo
   *   parado fora do repouso por ~250 ms, enquanto espera soltar, também. Isso
   *   acerta gatilhos que repousam em -1/+1 e o 0 que o Chrome reporta antes do
   *   primeiro movimento.
   * - Sem travar: eixos-sensor ficam de fora; um eixo que impede o repouso por
   *   ~2 s, ou que não para enquanto se segura por ~5 s, passa a ser tratado
   *   como sensor.
   *
   * `feed(snapshot, kind)` devolve { state, binding?, rejected? }.
   * kind "button": botão, metade de eixo ({ a, dir, rest }) ou direção de chapéu.
   * kind "stick": só eixos que repousam no centro; devolve { a, dir }.
   */
  function createCapture(base) {
    const rest = base.rest.slice();
    const noisy = new Set(base.noisy);
    const ignored = new Set(base.stuck);
    let phase = "settling";
    let phaseFrames = 0;
    let prev = rest.slice();
    const still = rest.map(() => 0);
    let restless = rest.map(() => 0); // leituras da fase em que o eixo mudou
    let buttonsSeen = new Map(); // i -> maior valor
    let peaks = new Map(); // j -> valor mais longe do repouso
    let hatsSeen = new Map(); // j -> última direção reta

    const isHat = (j) => rest[j] > 1.05;

    function axisCalm(cur, j) {
      if (noisy.has(j)) return true;
      if (isHat(j)) return decodeHat(cur.axes[j]) === null;
      return Math.abs(cur.axes[j] - (rest[j] ?? cur.axes[j])) <= ACTIVE_AXIS_DELTA;
    }
    const buttonsCalm = (cur) => cur.buttons.every((_, i) => ignored.has(i) || isIdleButton(cur, i));
    const axesCalm = (cur) => cur.axes.every((_, j) => axisCalm(cur, j));

    function track(cur) {
      for (let j = 0; j < cur.axes.length; j++) {
        if (rest[j] === undefined) rest[j] = cur.axes[j]; // eixo que apareceu depois
        const moved = Math.abs(cur.axes[j] - (prev[j] ?? cur.axes[j])) >= STABLE_DELTA;
        still[j] = moved ? 0 : (still[j] ?? 0) + 1;
        if (moved) restless[j] = (restless[j] ?? 0) + 1;
      }
      prev = cur.axes.slice();
      // Botão preso no início volta a valer depois de solto uma vez.
      for (const i of [...ignored]) if (isIdleButton(cur, i)) ignored.delete(i);
    }

    /** Eixo que mudou em mais da metade das leituras da fase: sensor. */
    function markRestlessAsNoisy() {
      restless.forEach((n, j) => {
        if (n > phaseFrames / 2 && !isHat(j)) noisy.add(j);
      });
      newPhaseCounters();
    }

    function newPhaseCounters() {
      phaseFrames = 0;
      restless = rest.map(() => 0);
    }

    function startHold() {
      phase = "holding";
      newPhaseCounters();
      buttonsSeen = new Map();
      peaks = new Map();
      hatsSeen = new Map();
    }

    function observe(cur, kind) {
      if (kind === "button") {
        cur.buttons.forEach((v, i) => {
          if (!ignored.has(i) && isActiveButton(cur, i)) buttonsSeen.set(i, Math.max(buttonsSeen.get(i) ?? 0, v, cur.pressed[i] ? 1 : 0));
        });
      }
      cur.axes.forEach((v, j) => {
        if (noisy.has(j)) return;
        if (isHat(j)) {
          const h = decodeHat(v);
          if (kind === "button" && h && Object.keys(h).length === 1) hatsSeen.set(j, Object.keys(h)[0]);
          return;
        }
        const r = rest[j];
        if (Math.abs(v - r) <= ACTIVE_AXIS_DELTA) return;
        const p = peaks.get(j);
        // O pico só avança no sentido do primeiro movimento: a soltura de um
        // gatilho que estava em 0 (Chrome) e para em -1 não é um novo pico.
        if (p === undefined) peaks.set(j, { sign: v > r ? 1 : -1, value: v });
        else if (p.sign * (v - p.value) > 0) p.value = v;
      });
    }

    /** Terminou de soltar? Botões soltos; eixos parados e de volta (ou longe do pico). */
    function released(cur) {
      if (!buttonsCalm(cur)) return false;
      for (let j = 0; j < cur.axes.length; j++) {
        if (noisy.has(j)) continue;
        if (isHat(j)) {
          if (decodeHat(cur.axes[j]) !== null) return false;
          continue;
        }
        const p = peaks.get(j);
        if (p === undefined) {
          if (!axisCalm(cur, j)) return false;
          continue;
        }
        const leftPeak = Math.abs(cur.axes[j] - p.value) >= ACCEPT_AXIS_DELTA || axisCalm(cur, j);
        if (!leftPeak || still[j] < RELEASE_FRAMES) return false;
      }
      return true;
    }

    function choose(cur, kind) {
      if (kind === "button" && buttonsSeen.size) {
        // Maior valor; em empate, o menor índice.
        const [i] = [...buttonsSeen.entries()].sort((x, y) => y[1] - x[1] || x[0] - y[0])[0];
        return { b: i };
      }
      let best = null;
      for (const [j, peak] of peaks) {
        const r = rest[j];
        if (kind === "stick" && Math.abs(r) >= 0.3) continue; // gatilho não é analógico
        const dev = Math.abs(peak.value - r);
        if (!best || dev > best.dev) best = { j, p: peak.value, dev };
      }
      const need = kind === "stick" ? ACCEPT_STICK_DELTA : ACCEPT_AXIS_DELTA;
      if (best && best.dev >= need) {
        const v = cur.axes[best.j];
        const dir = best.p > v ? 1 : -1;
        if (kind === "stick") return { a: best.j, dir };
        // Repouso no sentido do aperto: -1 (gatilho de -1 a 1 ou de 1 a -1) ou 0 (meio eixo).
        return { a: best.j, dir, rest: dir * v <= -0.5 ? -1 : 0 };
      }
      if (kind === "button" && hatsSeen.size) {
        const [j, dir] = [...hatsSeen.entries()][0];
        return { hat: j, dir };
      }
      return null;
    }

    function feed(cur, kind) {
      track(cur);
      phaseFrames += 1;

      if (phase === "settling") {
        for (let j = 0; j < cur.axes.length; j++) {
          if (!axisCalm(cur, j) && still[j] >= ADOPT_FRAMES && !isHat(j)) rest[j] = cur.axes[j];
        }
        if (phaseFrames > SETTLE_TIMEOUT_FRAMES) markRestlessAsNoisy();
        if (buttonsCalm(cur) && axesCalm(cur)) {
          phase = "listening";
          newPhaseCounters();
        }
        return { state: phase };
      }

      if (phase === "listening") {
        const anyButton = kind === "button" && cur.buttons.some((_, i) => !ignored.has(i) && isActiveButton(cur, i));
        if (anyButton || !axesCalm(cur)) {
          startHold();
          observe(cur, kind);
        }
        return { state: phase };
      }

      // holding
      observe(cur, kind);
      if (phaseFrames > HOLD_TIMEOUT_FRAMES) markRestlessAsNoisy();
      if (!released(cur)) return { state: "holding" };
      const binding = choose(cur, kind);
      // Zero dinâmico: cada eixo que se moveu repousa onde parou (sensores não).
      for (const j of peaks.keys()) if (!noisy.has(j)) rest[j] = cur.axes[j];
      phase = "settling";
      newPhaseCounters();
      return binding ? { state: "settling", binding } : { state: "settling", rejected: true };
    }

    return { feed, rest: () => rest.slice(), noisy: () => [...noisy] };
  }

  // ------------------------------------------------------------------ perfil calibrado

  /**
   * Junta a calibração ao perfil que estava em uso: o que foi calibrado
   * substitui; o que foi pulado continua como estava. Assim dá para
   * recalibrar só L2/R2 sem perder o resto do perfil automático.
   *
   * Para não haver disparo duplo nem fantasma, sai do perfil antigo:
   * - a mesma entrada usada por outro controle;
   * - o uso de um eixo capturado com outra natureza: um eixo que agora é
   *   gatilho (repouso -1) deixa de ser lido como D-Pad (repouso 0) ou como
   *   analógico; um eixo que agora é analógico deixa de ser lido como botão.
   * Pares legítimos ficam: calibrar D-Pad ← num eixo mantém o → no mesmo eixo,
   * e calibrar ↑ num chapéu mantém as outras direções do chapéu.
   */
  function mergeProfile(base, captured, name = "Calibração salva") {
    const b = validateProfile(base) || { buttons: {}, triggers: {}, sticks: {} };
    const c = validateProfile(captured) || { buttons: {}, triggers: {}, sticks: {} };
    const newBindings = [...Object.values(c.buttons), ...Object.values(c.triggers)].flat();
    // Natureza de cada eixo capturado: repouso do meio eixo (0 ou -1), ou "stick".
    const axisUse = new Map();
    for (const n of newBindings) if ("a" in n) axisUse.set(n.a, n.rest);
    for (const s of Object.values(c.sticks)) axisUse.set(s.a, "stick");

    const conflicts = (bd) => {
      if (newBindings.some((n) => sameBinding(n, bd))) return true;
      if ("a" in bd && axisUse.has(bd.a)) return axisUse.get(bd.a) !== bd.rest;
      return false;
    };
    const keep = (list) => list.filter((bd) => !conflicts(bd));

    const out = { id: "custom", name, buttons: {}, triggers: {}, sticks: {} };
    for (const group of ["buttons", "triggers"]) {
      for (const [k, list] of Object.entries(b[group])) {
        if (c[group][k]) continue;
        const rest = keep(list);
        if (rest.length) out[group][k] = rest;
      }
      Object.assign(out[group], c[group]);
    }
    // Analógico antigo sai se o eixo agora tem outro uso (gatilho, D-Pad ou outro analógico).
    for (const [k, s] of Object.entries(b.sticks)) {
      if (!c.sticks[k] && !axisUse.has(s.a)) out.sticks[k] = s;
    }
    Object.assign(out.sticks, c.sticks);
    return validateProfile(out);
  }

  const sameBinding = (x, y) => JSON.stringify(validBinding(x)) === JSON.stringify(validBinding(y));

  // ------------------------------------------------------------------ armazenamento

  /**
   * Lê o JSON salvo (Map gamepad.id -> { selected, custom? }). Qualquer coisa
   * fora do formato é descartada. Usa Map para que chaves como "__proto__"
   * não alterem objetos.
   */
  function parseSaved(json) {
    const out = new Map();
    if (typeof json !== "string" || json.length > MAX_SAVED_JSON) return out;
    let data;
    try {
      data = JSON.parse(json);
    } catch {
      return out;
    }
    if (!Array.isArray(data)) return out;
    for (const item of data.slice(-MAX_SAVED_PROFILES)) {
      if (!Array.isArray(item) || item.length !== 2 || typeof item[0] !== "string") continue;
      const key = sanitizeId(item[0]);
      const entry = item[1] && typeof item[1] === "object" ? item[1] : {};
      const custom = validateProfile(entry.custom);
      // "custom" e "auto" (automático com calibração guardada) exigem um perfil válido.
      const selected =
        entry.selected === "custom" || entry.selected === "auto"
          ? custom ? entry.selected : null
          : typeof entry.selected === "string" && Object.prototype.hasOwnProperty.call(BUILTIN_BY_ID, entry.selected)
            ? entry.selected
            : null;
      if (selected) out.set(key, custom ? { selected, custom } : { selected });
    }
    return out;
  }

  /** JSON para salvar; mantém só os `MAX_SAVED_PROFILES` mais recentes. */
  function serializeSaved(map) {
    const items = [...map.entries()].slice(-MAX_SAVED_PROFILES);
    return JSON.stringify(items.map(([k, v]) => [k, v.custom ? { selected: v.selected, custom: stripProfile(v.custom) } : { selected: v.selected }]));
  }

  const stripProfile = (p) => ({ id: p.id, name: p.name, buttons: p.buttons, triggers: p.triggers, sticks: p.sticks });

  root.PtaGamepad = Object.freeze({
    LOGICAL_BUTTONS, TRIGGERS, STICK_AXES, BUILTIN, BUILTIN_BY_ID,
    MAX_SAVED_PROFILES, MAX_BUTTON_INDEX, MAX_AXIS_INDEX,
    sanitizeId, validateProfile, chooseProfile, createReader, decodeHat,
    snapshot, createBaseline, baselineFrom, describeActivity, createCapture, mergeProfile,
    sameBinding, parseSaved, serializeSaved,
  });
})(typeof globalThis !== "undefined" ? globalThis : this);
