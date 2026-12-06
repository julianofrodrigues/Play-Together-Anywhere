/**
 * (v0.4.3) Distribui as manetes físicas do PC em até 4 posições (P1 a P4) de
 * forma ESTÁVEL.
 *
 * Antes, a posição era a ordem da lista atual: se uma manete sumia por um
 * instante (cabo, janela sem foco), a outra "subia" para P1 e, quando a primeira
 * voltava, tudo trocava de lugar. Aqui cada manete guarda a posição que ganhou
 * (pelo `index` da Gamepad API) até desconectar de verdade. Uma manete nova
 * ocupa a menor posição livre.
 */
export interface IndexedPad {
  index: number;
}

export class PadSlots {
  private byIndex = new Map<number, number>();
  private readonly max: number;

  constructor(max = 4) {
    this.max = max;
  }

  /** Devolve, para cada posição (0 a max-1), a manete que a ocupa ou `null`. */
  assign<T extends IndexedPad>(pads: readonly T[]): (T | null)[] {
    const out: (T | null)[] = Array.from({ length: this.max }, () => null);
    // Quem já tinha posição continua nela. Uma manete que sumiu por um instante
    // mantém a posição "reservada": se ela voltar, volta para o mesmo lugar.
    for (const p of pads) {
      const slot = this.byIndex.get(p.index);
      if (slot !== undefined && slot < this.max) out[slot] = p;
    }
    // Quem é novo prefere uma posição que ninguém (nem uma manete ausente) reserva.
    const reserved = new Set(this.byIndex.values());
    for (const p of [...pads].sort((a, b) => a.index - b.index)) {
      if (this.byIndex.has(p.index)) continue;
      let free = out.findIndex((o, i) => o === null && !reserved.has(i));
      if (free < 0) {
        // Só sobraram posições reservadas por manetes ausentes: a mais baixa é cedida.
        free = out.indexOf(null);
        if (free < 0) break;
        for (const [idx, s] of this.byIndex) if (s === free) this.byIndex.delete(idx);
      }
      this.byIndex.set(p.index, free);
      reserved.add(free);
      out[free] = p;
    }
    return out;
  }

  reset(): void {
    this.byIndex.clear();
  }
}
