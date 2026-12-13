/**
 * (v0.5.4) Repasse dos celulares pareados neste aparelho para a transmissão que ele assiste.
 *
 * Cenário: o notebook transmite para o PC e para o tablet. Um celular sem app abre a página do
 * controle do tablet (QR Code do tablet) e quer jogar no notebook. O tablet não tem controle
 * virtual (ViGEmBus é só do Windows), então os comandos do celular precisam seguir pelo canal
 * "input" da transmissão que o tablet assiste. No PC acontece o mesmo: antes isso só funcionava
 * por acaso (o controle virtual do celular reaparecia na Gamepad API do player).
 *
 * O Rust entrega cada pacote (evento `relay-input`, já validado). Aqui ficam as regras puras,
 * testadas no Node (tests/relay.test.mjs): número da manete no canal, reenvio periódico (o canal
 * não retransmite) e "soltar tudo" ao sair.
 */

/** Cópia do pacote com outra sequência (bytes 14 e 15). Igual a `withSeq` de remotePlay.ts. */
// Sem importar remotePlay.ts: o Node roda este arquivo direto nos testes e não resolve imports
// relativos sem extensão.
function withSeq(packet: Uint8Array, seq: number): Uint8Array {
  const out = new Uint8Array(packet);
  out[14] = seq & 0xff;
  out[15] = (seq >> 8) & 0xff;
  return out;
}

/** Igual a `RELAY_PAD_BASE` em src-tauri/src/stream/sender.rs: o slot N daqui vira a manete 3 + N. */
export const RELAY_PAD_BASE = 4;
/** Slots do hub deste aparelho (P1 a P4). */
export const RELAY_SLOTS = 4;
/** O canal "input" não retransmite: o estado de cada celular é reenviado neste intervalo. */
export const RELAY_HEARTBEAT_MS = 100;
/** Quantas vezes o estado neutro é reenviado antes de parar (o celular só soltou tudo). */
export const NEUTRAL_REPEATS = 3;

/** Número da manete no canal "input" para o slot 1 a 4 deste aparelho, ou `null`. */
export function relayPadIndex(slot: unknown): number | null {
  if (typeof slot !== "number" || !Number.isInteger(slot) || slot < 1 || slot > RELAY_SLOTS) return null;
  return RELAY_PAD_BASE + slot - 1;
}

/** Pacote do evento `relay-input` (números vindos do Rust). Fora do formato = `null`. */
export function relayPacket(raw: unknown): Uint8Array | null {
  if (!Array.isArray(raw) || raw.length !== 16) return null;
  if (!raw.every((b) => Number.isInteger(b) && b >= 0 && b <= 255)) return null;
  if (raw[0] !== 1) return null; // versão do protocolo
  return Uint8Array.from(raw as number[]);
}

/** Nada apertado (botões, gatilhos e analógicos zerados; flags e sequência não contam). */
export function isNeutral(p: Uint8Array): boolean {
  for (let i = 2; i < 14; i++) if (p[i] !== 0) return false;
  return true;
}

interface Entry {
  packet: Uint8Array;
  changed: boolean;
  sentAt: number;
  neutralSent: number;
  seq: number;
}

export interface RelaySend {
  index: number;
  packet: Uint8Array;
}

/** Último estado de cada celular repassado e quando ele precisa sair de novo. */
export class RelayBuffer {
  private readonly slots = new Map<number, Entry>();

  /** Guarda o pacote do slot. Devolve `false` se o slot ou o pacote forem inválidos. */
  push(slot: unknown, raw: unknown): boolean {
    const index = relayPadIndex(slot);
    const packet = relayPacket(raw);
    if (index === null || !packet) return false;
    const prev = this.slots.get(index);
    this.slots.set(index, { packet, changed: true, sentAt: prev?.sentAt ?? -Infinity, neutralSent: 0, seq: prev?.seq ?? 0 });
    return true;
  }

  /** O que enviar agora: o que mudou e o que não sai há `RELAY_HEARTBEAT_MS`. */
  due(now: number): RelaySend[] {
    const out: RelaySend[] = [];
    for (const [index, e] of this.slots) {
      if (!e.changed && now - e.sentAt < RELAY_HEARTBEAT_MS) continue;
      out.push({ index, packet: withSeq(e.packet, e.seq) });
      e.seq = (e.seq + 1) & 0xffff;
      e.changed = false;
      e.sentAt = now;
      if (isNeutral(e.packet) && ++e.neutralSent >= NEUTRAL_REPEATS) this.slots.delete(index);
    }
    return out;
  }

  /** Solta tudo (player minimizado ou fechado): um pacote neutro por slot ativo, e esquece. */
  release(): RelaySend[] {
    const out: RelaySend[] = [];
    for (const [index, e] of this.slots) {
      const neutral = new Uint8Array(16);
      neutral[0] = 1;
      neutral[1] = e.packet[1];
      out.push({ index, packet: withSeq(neutral, e.seq) });
    }
    this.slots.clear();
    return out;
  }

  get size(): number {
    return this.slots.size;
  }
}
