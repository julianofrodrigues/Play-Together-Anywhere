/**
 * (v0.5.5) Mouse do PC controlando a tela de um celular transmitido.
 *
 * O player mostra a imagem do celular com `object-fit: contain`: sobram faixas pretas quando a
 * proporção da janela é diferente da do celular. Este módulo converte a posição do mouse (pixels
 * da janela) para a posição **normalizada** (0 a 1) sobre a imagem transmitida, já descontando as
 * faixas, e monta as mensagens que o celular entende (`src-tauri/src/stream/touch.rs`).
 *
 * Contrato (JSON de texto no canal "input", até 256 bytes):
 * - `{"type":"pointer","id":0,"action":"down|move|up|cancel","x":0.5,"y":0.25,"pressure":1}`
 * - `{"type":"pointer","action":"scroll","x":0.5,"y":0.5,"dx":0,"dy":-0.2}` (roda do mouse)
 * - O celular responde `{"type":"caps","touch":true}` quando o dono permitiu o controle.
 *
 * O canal "input" não retransmite: um `up` perdido deixaria o dedo preso na tela. Por isso `up` e
 * `cancel` vão `RELEASE_REPEATS` vezes (o celular ignora repetições) e, enquanto o botão está
 * apertado, a posição é reenviada a cada `KEEPALIVE_MS` (o celular solta dedos sem notícia).
 */

/** Retângulo em pixels (o mesmo formato de `DOMRect`). */
export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface Norm {
  x: number;
  y: number;
}

export type PointerAction = "down" | "move" | "up" | "cancel" | "scroll";

/** Quantas vezes `up` e `cancel` são enviados (o canal pode perder pacotes). */
export const RELEASE_REPEATS = 3;
/** Intervalo do reenvio da posição com o botão apertado. */
export const KEEPALIVE_MS = 100;
/** Maior rolagem por evento da roda, em fração da tela (o celular aceita até 0,5: `MAX_SCROLL` do touch.rs). */
export const MAX_SCROLL = 0.4;
/** Pixels de roda que equivalem a `MAX_SCROLL`. */
const WHEEL_FULL_PX = 400;

const clamp01 = (v: number): number => Math.min(1, Math.max(0, v));

/**
 * Onde a imagem realmente aparece dentro de `box` com `object-fit: contain`
 * (centralizada, com faixas pretas nos lados ou em cima e embaixo).
 * `null` se o tamanho do vídeo ainda é desconhecido.
 */
export function containRect(videoW: number, videoH: number, box: Box): Box | null {
  if (!(videoW > 0) || !(videoH > 0) || !(box.width > 0) || !(box.height > 0)) return null;
  const scale = Math.min(box.width / videoW, box.height / videoH);
  const width = videoW * scale;
  const height = videoH * scale;
  return { left: box.left + (box.width - width) / 2, top: box.top + (box.height - height) / 2, width, height };
}

/**
 * Posição normalizada (0 a 1) sobre a imagem. Fora da imagem (nas faixas pretas) devolve `null`,
 * a menos que `clamp` seja verdadeiro (arrastar para fora da borda segura o dedo na borda).
 */
export function normalize(clientX: number, clientY: number, box: Box, videoW: number, videoH: number, clamp = false): Norm | null {
  const r = containRect(videoW, videoH, box);
  if (!r || !Number.isFinite(clientX) || !Number.isFinite(clientY)) return null;
  const x = (clientX - r.left) / r.width;
  const y = (clientY - r.top) / r.height;
  if (!clamp && (x < 0 || x > 1 || y < 0 || y > 1)) return null;
  return { x: clamp01(x), y: clamp01(y) };
}

/** Arredonda para 4 casas (mantém a mensagem curta; 1/10000 da tela é menos que um pixel). */
const r4 = (v: number): number => Math.round(v * 10000) / 10000;

export function pointerMessage(action: PointerAction, p: Norm, pressure = 1, id = 0, delta?: Norm): string {
  const m: Record<string, unknown> = { type: "pointer", action, x: r4(p.x), y: r4(p.y) };
  if (id !== 0) m.id = id;
  if (pressure !== 1) m.pressure = r4(clamp01(pressure));
  if (delta) {
    m.dx = r4(delta.x);
    m.dy = r4(delta.y);
  }
  return JSON.stringify(m);
}

/** Lê o aviso do celular. Qualquer outra coisa (inclusive texto de versões futuras) devolve `null`. */
export function parseCaps(text: unknown): { touch: boolean } | null {
  if (typeof text !== "string" || text.length > 256) return null;
  try {
    const v = JSON.parse(text) as { type?: unknown; touch?: unknown };
    if (v && v.type === "caps" && typeof v.touch === "boolean") return { touch: v.touch };
  } catch {
    /* texto que não é JSON */
  }
  return null;
}

/** Quanto a roda do mouse desliza o dedo: roda para baixo (deltaY > 0) = dedo sobe na tela. */
export function wheelDelta(deltaY: number): number {
  if (!Number.isFinite(deltaY)) return 0;
  const d = Math.max(-MAX_SCROLL, Math.min(MAX_SCROLL, (deltaY / WHEEL_FULL_PX) * MAX_SCROLL));
  return d === 0 ? 0 : -d; // sem "-0"
}

/**
 * Estado do "dedo" do mouse. O botão esquerdo é o toque. Não conhece o DOM: o player chama os
 * métodos com posições já normalizadas, e `send` entrega o texto ao canal.
 */
export class MousePointer {
  private pos: Norm | null = null;
  private pressure = 1;
  private lastSent = 0;
  private readonly send: (text: string) => void;

  constructor(send: (text: string) => void) {
    this.send = send;
  }

  get isDown(): boolean {
    return this.pos !== null;
  }

  down(p: Norm, now: number, pressure = 1): void {
    if (this.pos) return; // dedo já na tela (evento duplicado)
    this.pos = p;
    this.pressure = pressure;
    this.lastSent = now;
    this.send(pointerMessage("down", p, pressure));
  }

  move(p: Norm, now: number): void {
    if (!this.pos) return;
    this.pos = p;
    this.lastSent = now;
    this.send(pointerMessage("move", p, this.pressure));
  }

  up(p: Norm): void {
    this.release("up", p);
  }

  /** Solta sem completar o toque (janela perdeu o foco, player minimizado, permissão retirada). */
  cancel(): void {
    if (this.pos) this.release("cancel", this.pos);
  }

  private release(action: "up" | "cancel", p: Norm): void {
    if (!this.pos) return;
    this.pos = null;
    for (let i = 0; i < RELEASE_REPEATS; i++) this.send(pointerMessage(action, p, 0));
  }

  /** Chamado com frequência: com o botão apertado, reenvia a posição a cada `KEEPALIVE_MS`. */
  keepAlive(now: number): void {
    if (!this.pos || now - this.lastSent < KEEPALIVE_MS) return;
    this.lastSent = now;
    this.send(pointerMessage("move", this.pos, this.pressure));
  }

  wheel(p: Norm, deltaY: number): void {
    const dy = wheelDelta(deltaY);
    if (dy === 0) return;
    this.send(pointerMessage("scroll", p, 1, 0, { x: 0, y: dy }));
  }
}
