/**
 * (v0.5.4) Tipo de controle virtual pedido ao PC: XInput (Xbox 360) ou D-Input (DualShock 4).
 *
 * Mesma regra da página do controle servida pelo PC (src-tauri/controller/controller.js): o modo
 * vai no bit 1 das flags de cada pacote (`FLAG_DINPUT` em src-tauri/src/protocol.rs), e o PC troca
 * o controle virtual do slot (no máximo uma vez por segundo). Funções puras, testadas no Node
 * (tests/pad-layout.test.mjs).
 */

export type PadLayout = "xinput" | "dinput";

/** Mesmo valor de `FLAG_DINPUT` em protocol.rs. */
export const FLAG_DINPUT = 0x02;

/** Mesma chave de preferência do app (o celular guarda a escolha). */
export const LAYOUT_KEY = "pta.padLayout";

/** Valor salvo (ou qualquer outra coisa) para um layout válido; o padrão é XInput. */
export function parseLayout(v: unknown): PadLayout {
  return v === "dinput" ? "dinput" : "xinput";
}

/** Cópia do pacote de 16 bytes com o bit de D-Input ligado ou desligado. Nada mais muda. */
export function withLayout(packet: Uint8Array, layout: PadLayout): Uint8Array {
  if (packet.length !== 16) throw new Error("pacote de entrada inválido");
  const out = new Uint8Array(packet);
  out[1] = layout === "dinput" ? out[1] | FLAG_DINPUT : out[1] & ~FLAG_DINPUT;
  return out;
}

/** Rótulos dos botões na tela para cada layout (ordem: Xbox, PlayStation). */
export const LAYOUT_LABELS: Record<string, readonly [string, string]> = {
  LT: ["LT", "L2"],
  RT: ["RT", "R2"],
  LB: ["LB", "L1"],
  RB: ["RB", "R1"],
};

export function buttonLabel(name: keyof typeof LAYOUT_LABELS, layout: PadLayout): string {
  const l = LAYOUT_LABELS[name];
  return layout === "dinput" ? l[1] : l[0];
}

/** Texto do botão que troca o layout (igual ao da página do controle). */
export function layoutChip(layout: PadLayout): string {
  return layout === "dinput" ? "🎮 D-Input (PS)" : "🎮 XInput (Xbox)";
}
