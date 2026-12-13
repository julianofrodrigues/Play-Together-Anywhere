<script setup lang="ts">
import { onUnmounted, ref } from "vue";
import { BTN, type ButtonName, dpadMask, neutralLogical, newlyPressed, type PadLogical, stickVector } from "../../composables/touchPad";
import { buttonLabel, type PadLayout } from "../../composables/padLayout";
import { tap } from "../../composables/useHaptics";

/**
 * (v0.5.4) `layout`: "dinput" mostra os rótulos e símbolos do PlayStation (L1/L2, △ ○ ✕ □) e as
 * cores do layout PlayStation, como na página do controle. Os bits enviados são os mesmos; o modo
 * vai na flag do pacote (quem envia aplica `withLayout`).
 */
const props = withDefaults(defineProps<{ layout?: PadLayout }>(), { layout: "xinput" });

/**
 * (v0.5.2) Controle virtual estilo Xbox completo, para o celular deitado.
 *
 * Multitoque por Pointer Events (cada dedo é um ponteiro): vários botões, D-Pad com diagonais e os
 * dois analógicos ao mesmo tempo. Arrastar o dedo de um botão para outro troca o botão apertado,
 * como na página do controle (src-tauri/controller/controller.js). Cada botão novo dá um toque tátil.
 */
const emit = defineEmits<{ change: [state: PadLogical] }>();

type Pointer =
  | { kind: "press"; el: HTMLElement; dpad: number }
  | { kind: "stick"; el: HTMLElement; side: "left" | "right" };

const root = ref<HTMLElement | null>(null);
const pointers = new Map<number, Pointer>();
const sticks = { left: { x: 0, y: 0 }, right: { x: 0, y: 0 } };
let last = neutralLogical();

function controlAt(x: number, y: number): HTMLElement | null {
  const el = document.elementFromPoint(x, y);
  const hit = el instanceof Element ? el.closest<HTMLElement>("[data-btn],[data-trigger],[data-dpad],[data-stick]") : null;
  return hit && root.value?.contains(hit) ? hit : null;
}

function dpadAt(el: HTMLElement, e: PointerEvent): number {
  const r = el.getBoundingClientRect();
  return dpadMask((e.clientX - (r.left + r.width / 2)) / (r.width / 2), (e.clientY - (r.top + r.height / 2)) / (r.height / 2));
}

function moveStick(p: Extract<Pointer, { kind: "stick" }>, e: PointerEvent): void {
  const r = p.el.getBoundingClientRect();
  const radius = r.width / 2;
  const v = stickVector(e.clientX - (r.left + radius), e.clientY - (r.top + radius), radius * 0.7);
  sticks[p.side] = { x: v.x, y: v.y };
  const knob = p.el.firstElementChild as HTMLElement | null;
  if (knob) knob.style.transform = `translate(${v.px}px, ${v.py}px)`;
}

function resetStick(p: Extract<Pointer, { kind: "stick" }>): void {
  sticks[p.side] = { x: 0, y: 0 };
  const knob = p.el.firstElementChild as HTMLElement | null;
  if (knob) knob.style.transform = "";
}

function assign(el: HTMLElement, e: PointerEvent): Pointer {
  const side = el.dataset.stick;
  if (side === "left" || side === "right") {
    const p: Pointer = { kind: "stick", el, side };
    moveStick(p, e);
    return p;
  }
  return { kind: "press", el, dpad: el.hasAttribute("data-dpad") ? dpadAt(el, e) : 0 };
}

/** Só mexe na classe quando muda (evita recalcular estilo a cada movimento do dedo). */
function setDown(el: Element, on: boolean): void {
  if (el.classList.contains("is-down") !== on) el.classList.toggle("is-down", on);
}

function apply(): void {
  const next = neutralLogical();
  const down = new Set<Element>();
  for (const p of pointers.values()) {
    if (p.kind !== "press") continue;
    const { btn, trigger } = p.el.dataset;
    if (btn && btn in BTN) next.buttons |= BTN[btn as ButtonName];
    if (trigger === "lt") next.lt = 1;
    if (trigger === "rt") next.rt = 1;
    if (p.el.hasAttribute("data-dpad")) next.buttons |= p.dpad;
    else down.add(p.el);
  }
  next.lx = sticks.left.x;
  next.ly = sticks.left.y;
  next.rx = sticks.right.x;
  next.ry = sticks.right.y;

  const host = root.value;
  if (host) {
    for (const el of host.querySelectorAll(".is-down")) if (!down.has(el) && !el.closest("[data-dpad]")) setDown(el, false);
    for (const el of down) setDown(el, true);
    for (const el of host.querySelectorAll<HTMLElement>("[data-dir]")) {
      setDown(el, (next.buttons & BTN[el.dataset.dir as ButtonName]) !== 0);
    }
  }

  if (newlyPressed(last, next)) tap();
  last = next;
  emit("change", next);
}

function onDown(e: PointerEvent): void {
  e.preventDefault();
  const el = controlAt(e.clientX, e.clientY);
  if (!el) return;
  pointers.set(e.pointerId, assign(el, e));
  apply();
}

function onMove(e: PointerEvent): void {
  const p = pointers.get(e.pointerId);
  if (!p) return;
  e.preventDefault();
  if (p.kind === "stick") {
    moveStick(p, e);
  } else {
    const el = controlAt(e.clientX, e.clientY);
    if (el && el !== p.el && !el.dataset.stick) pointers.set(e.pointerId, assign(el, e));
    else if (el && el === p.el && el.hasAttribute("data-dpad")) p.dpad = dpadAt(el, e);
    // Dedo no vão entre botões: continua apertado (evita o botão piscar perto da borda).
  }
  apply();
}

function onEnd(e: PointerEvent): void {
  const p = pointers.get(e.pointerId);
  if (!p) return;
  if (p.kind === "stick") resetStick(p);
  pointers.delete(e.pointerId);
  apply();
}

/** Solta tudo (manete física assumiu, app foi para segundo plano). */
function release(): void {
  for (const p of pointers.values()) if (p.kind === "stick") resetStick(p);
  pointers.clear();
  apply();
}

onUnmounted(() => pointers.clear());
defineExpose({ release });
</script>

<template>
  <section
    ref="root"
    class="touch-pad"
    :data-layout="props.layout"
    aria-label="Controle virtual"
    @pointerdown="onDown"
    @pointermove="onMove"
    @pointerup="onEnd"
    @pointercancel="onEnd"
    @lostpointercapture="onEnd"
    @contextmenu.prevent
  >
    <div class="shoulders shoulders--left">
      <div class="tbtn trigger" data-trigger="lt">{{ buttonLabel("LT", props.layout) }}</div>
      <div class="tbtn bumper" data-btn="LB">{{ buttonLabel("LB", props.layout) }}</div>
    </div>
    <div class="shoulders shoulders--right">
      <div class="tbtn bumper" data-btn="RB">{{ buttonLabel("RB", props.layout) }}</div>
      <div class="tbtn trigger" data-trigger="rt">{{ buttonLabel("RT", props.layout) }}</div>
    </div>

    <div class="zone zone--lstick">
      <div class="stick" data-stick="left"><div class="knob"></div></div>
      <div class="tbtn small" data-btn="LS">L3</div>
    </div>

    <div class="zone zone--dpad">
      <div class="dpad" data-dpad>
        <span class="dpad__up" data-dir="DPAD_UP"></span>
        <span class="dpad__down" data-dir="DPAD_DOWN"></span>
        <span class="dpad__left" data-dir="DPAD_LEFT"></span>
        <span class="dpad__right" data-dir="DPAD_RIGHT"></span>
      </div>
    </div>

    <div class="zone zone--center">
      <div class="tbtn small" data-btn="SELECT">⧉ Select</div>
      <div class="tbtn home" data-btn="HOME">Home</div>
      <div class="tbtn small" data-btn="START">☰ Start</div>
    </div>

    <!-- Símbolos PS em SVG (os mesmos da página do controle): alinhados em qualquer fonte. -->
    <div class="zone zone--face">
      <div class="face">
        <div class="tbtn face__y" data-btn="Y" aria-label="Y / Triângulo">
          <svg v-if="props.layout === 'dinput'" class="glyph-ps" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5.6 19 17.6H5Z" /></svg>
          <template v-else>Y</template>
        </div>
        <div class="tbtn face__x" data-btn="X" aria-label="X / Quadrado">
          <svg v-if="props.layout === 'dinput'" class="glyph-ps" viewBox="0 0 24 24" aria-hidden="true">
            <rect x="6.4" y="6.4" width="11.2" height="11.2" />
          </svg>
          <template v-else>X</template>
        </div>
        <div class="tbtn face__b" data-btn="B" aria-label="B / Círculo">
          <svg v-if="props.layout === 'dinput'" class="glyph-ps" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="6.3" /></svg>
          <template v-else>B</template>
        </div>
        <div class="tbtn face__a" data-btn="A" aria-label="A / Xis">
          <svg v-if="props.layout === 'dinput'" class="glyph-ps" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6 18 18M18 6 6 18" /></svg>
          <template v-else>A</template>
        </div>
      </div>
    </div>

    <div class="zone zone--rstick">
      <div class="tbtn small" data-btn="RS">R3</div>
      <div class="stick" data-stick="right"><div class="knob"></div></div>
    </div>
  </section>
</template>

<style scoped>
/* Mesmas cores de identidade da página do controle (src-tauri/controller/controller.css). */
.touch-pad {
  --face-a: #3ddc84;
  --face-b: #ef233c;
  --face-x: #4f8cff;
  --face-y: #facc15;
  --control-border-width: 2px;
  position: absolute;
  inset: 0;
  touch-action: none;
  -webkit-user-select: none;
  user-select: none;
  -webkit-touch-callout: none;
  -webkit-tap-highlight-color: transparent;
}

/*
 * (v0.5.5) Tema por `html[data-theme]` SEM `:global(...)`. Num <style scoped>, o Vue troca o
 * seletor inteiro pelo que está dentro de `:global()`: `:global(html[...]) .touch-pad[...]`
 * virava só `html[...]`. Da v0.5.4 até aqui, no tema Claro, o azul do PlayStation valia para o app
 * inteiro (até no XInput e no painel), e no D-Input os botões ✕ ○ □ △ ficavam com as cores do
 * tema Escuro. Escrito assim, o Vue compila `html[...] .touch-pad[data-v-…]`, que é o esperado.
 */
html[data-theme="light-xbox360"] .touch-pad {
  --face-a: #107c10;
  --face-b: #b3261e;
  --face-x: #1d5fd1;
  --face-y: #9a6700;
  --control-border-width: 1.5px;
}

/* (v0.5.4) Layout PlayStation: as mesmas cores da página do controle (controller.css). */
.touch-pad[data-layout="dinput"] {
  --face-a: #6ea8ff; /* ✕ */
  --face-b: #ff5a5f; /* ○ */
  --face-x: #f472b6; /* □ */
  --face-y: #38bdf8; /* △ */
}

/*
 * No tema Claro, os destaques verdes do Xbox viram azul no layout PlayStation: mesmos valores de
 * `:root[data-theme="light-xbox360"][data-layout="playstation"]` em controller.css. A barra da
 * tela de controle recebe o mesmo azul em ControllerView.vue.
 */
html[data-theme="light-xbox360"] .touch-pad[data-layout="dinput"] {
  --accent: #0b5cc4;
  --accent-bright: #2b7de9;
  --border-strong: #0b5cc4;
  --focus-ring: #2b7de9;
  --face-a: #1d5fd1;
  --face-b: #b3261e;
  --face-x: #b8327a;
  --face-y: #0369a1;
}

.glyph-ps {
  display: block;
  width: 62%;
  height: 62%;
  fill: none;
  stroke: currentColor;
  stroke-width: 2.2;
  stroke-linecap: round;
  stroke-linejoin: round;
  pointer-events: none;
}

.zone,
.shoulders {
  position: absolute;
  display: flex;
  align-items: center;
  gap: 2vmin;
}

.tbtn {
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 700;
  color: var(--text);
  background: var(--surface-raised);
  border: var(--control-border-width) solid var(--border-strong);
  box-shadow: var(--glow);
  transition:
    background-color 60ms,
    color 60ms;
}

/* Pressionado: só a cor muda, nunca o tamanho (evita o botão "fugir" do dedo e piscar). */
.tbtn.is-down,
.dpad span.is-down {
  color: var(--on-accent);
  background: var(--accent);
}

.shoulders {
  top: max(4px, env(safe-area-inset-top));
}
.shoulders--left {
  left: max(8px, env(safe-area-inset-left));
}
.shoulders--right {
  right: max(8px, env(safe-area-inset-right));
}
/*
 * (v0.5.4) Botões cerca de 15% menores que na v0.5.2: mais imagem livre no Remote Play, com a
 * mesma opacidade. Select, Home e Start foram para o topo (abaixo da barra), deixando o centro
 * da tela limpo.
 */
.trigger,
.bumper {
  width: 15vmin;
  height: 10.5vmin;
  font-size: 3.6vmin;
}
.trigger {
  border-radius: 5vmin 5vmin 2vmin 2vmin;
}
.bumper {
  border-radius: 2vmin;
}

.stick {
  position: relative;
  width: 31vmin;
  height: 31vmin;
  border-radius: 50%;
  background: radial-gradient(circle, var(--surface-raised) 0 55%, var(--surface) 56%);
  border: var(--control-border-width) solid var(--border-strong);
  box-shadow: var(--glow);
}

.knob {
  position: absolute;
  top: 50%;
  left: 50%;
  width: 13vmin;
  height: 13vmin;
  margin: -6.5vmin 0 0 -6.5vmin;
  border-radius: 50%;
  background: var(--surface);
  border: 2px solid var(--accent-bright);
  pointer-events: none;
  will-change: transform;
}

.small {
  min-width: 9vmin;
  height: 7vmin;
  padding: 0 1.8vmin;
  font-size: 2.9vmin;
  border-radius: 3.5vmin;
}

.home {
  width: 9vmin;
  height: 9vmin;
  font-size: 2.5vmin;
  border-radius: 50%;
  color: var(--accent-bright);
}

.zone--lstick {
  left: max(5vw, env(safe-area-inset-left));
  top: 20vh;
  flex-direction: column;
  align-items: flex-start;
}
.zone--rstick {
  right: 25vw;
  bottom: 5vh;
  flex-direction: column-reverse;
  align-items: flex-end;
}
.zone--dpad {
  left: 27vw;
  bottom: 5vh;
}
.zone--face {
  right: max(4vw, env(safe-area-inset-right));
  top: 18vh;
}
/* (v0.5.4) No topo, logo abaixo da barra (tela de controle) ou do indicador (Remote Play). */
.zone--center {
  left: 50%;
  top: calc(max(6px, env(safe-area-inset-top)) + 40px);
  transform: translateX(-50%);
  gap: 2.5vmin;
}

.dpad {
  position: relative;
  width: 27vmin;
  height: 27vmin;
}
.dpad span {
  position: absolute;
  width: 33.4%;
  height: 33.4%;
  background: var(--surface-raised);
  border: var(--control-border-width) solid var(--border-strong);
  pointer-events: none;
}
.dpad__up {
  top: 0;
  left: 33.3%;
}
.dpad__down {
  bottom: 0;
  left: 33.3%;
}
.dpad__left {
  top: 33.3%;
  left: 0;
}
.dpad__right {
  top: 33.3%;
  right: 0;
}

.face {
  position: relative;
  width: 34vmin;
  height: 34vmin;
}
.face .tbtn {
  position: absolute;
  width: 12vmin;
  height: 12vmin;
  font-size: 4.8vmin;
  border-radius: 50%;
}
.face__y {
  top: 0;
  left: 11vmin;
  color: var(--face-y);
}
.face__a {
  bottom: 0;
  left: 11vmin;
  color: var(--face-a);
}
.face__x {
  top: 11vmin;
  left: 0;
  color: var(--face-x);
}
.face__b {
  top: 11vmin;
  right: 0;
  color: var(--face-b);
}
</style>
