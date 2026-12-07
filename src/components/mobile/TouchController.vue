<script setup lang="ts">
import { onUnmounted, ref } from "vue";
import { BTN, type ButtonName, dpadMask, neutralLogical, newlyPressed, type PadLogical, stickVector } from "../../composables/touchPad";
import { tap } from "../../composables/useHaptics";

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
    aria-label="Controle virtual"
    @pointerdown="onDown"
    @pointermove="onMove"
    @pointerup="onEnd"
    @pointercancel="onEnd"
    @lostpointercapture="onEnd"
    @contextmenu.prevent
  >
    <div class="shoulders shoulders--left">
      <div class="tbtn trigger" data-trigger="lt">LT</div>
      <div class="tbtn bumper" data-btn="LB">LB</div>
    </div>
    <div class="shoulders shoulders--right">
      <div class="tbtn bumper" data-btn="RB">RB</div>
      <div class="tbtn trigger" data-trigger="rt">RT</div>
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

    <div class="zone zone--face">
      <div class="face">
        <div class="tbtn face__y" data-btn="Y">Y</div>
        <div class="tbtn face__x" data-btn="X">X</div>
        <div class="tbtn face__b" data-btn="B">B</div>
        <div class="tbtn face__a" data-btn="A">A</div>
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

:global(html[data-theme="light-xbox360"]) .touch-pad {
  --face-a: #107c10;
  --face-b: #b3261e;
  --face-x: #1d5fd1;
  --face-y: #9a6700;
  --control-border-width: 1.5px;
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
.trigger,
.bumper {
  width: 17vmin;
  height: 12vmin;
  font-size: 4vmin;
}
.trigger {
  border-radius: 6vmin 6vmin 2vmin 2vmin;
}
.bumper {
  border-radius: 2vmin;
}

.stick {
  position: relative;
  width: 36vmin;
  height: 36vmin;
  border-radius: 50%;
  background: radial-gradient(circle, var(--surface-raised) 0 55%, var(--surface) 56%);
  border: var(--control-border-width) solid var(--border-strong);
  box-shadow: var(--glow);
}

.knob {
  position: absolute;
  top: 50%;
  left: 50%;
  width: 15vmin;
  height: 15vmin;
  margin: -7.5vmin 0 0 -7.5vmin;
  border-radius: 50%;
  background: var(--surface);
  border: 2px solid var(--accent-bright);
  pointer-events: none;
  will-change: transform;
}

.small {
  min-width: 10vmin;
  height: 8vmin;
  padding: 0 2vmin;
  font-size: 3.2vmin;
  border-radius: 4vmin;
}

.home {
  width: 12vmin;
  height: 12vmin;
  font-size: 3vmin;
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
.zone--center {
  left: 50%;
  top: 30vh;
  transform: translateX(-50%);
  gap: 3vmin;
}

.dpad {
  position: relative;
  width: 32vmin;
  height: 32vmin;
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
  width: 40vmin;
  height: 40vmin;
}
.face .tbtn {
  position: absolute;
  width: 14vmin;
  height: 14vmin;
  font-size: 5.5vmin;
  border-radius: 50%;
}
.face__y {
  top: 0;
  left: 13vmin;
  color: var(--face-y);
}
.face__a {
  bottom: 0;
  left: 13vmin;
  color: var(--face-a);
}
.face__x {
  top: 13vmin;
  left: 0;
  color: var(--face-x);
}
.face__b {
  top: 13vmin;
  right: 0;
  color: var(--face-b);
}
</style>
