import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { RelayBuffer, type RelaySend } from "./relay";

/** Mesmo nome de `RELAY_EVENT` em src-tauri/src/controllers.rs. */
export const RELAY_EVENT = "relay-input";

interface RelayedPad {
  slot: number;
  packet: number[];
}

/**
 * (v0.5.4) Liga o repasse dos celulares deste aparelho enquanto o player está aberto e visível.
 * Os pacotes ficam em `buffer`; quem tem o canal "input" chama `buffer.due()` no próprio laço de
 * envio. `stop()` desliga no Rust (que devolve os controles virtuais locais) e devolve os pacotes
 * neutros que soltam os botões do outro lado.
 */
export function useRelay() {
  const buffer = new RelayBuffer();
  /** Muda a cada start/stop: um start antigo que termina depois não religa nada. */
  let gen = 0;
  let unlisten: (() => void) | undefined;

  async function start(): Promise<void> {
    if (gen % 2 === 1) return; // já ligado
    const mine = ++gen;
    try {
      const off = await listen<RelayedPad>(RELAY_EVENT, (e) => {
        if (gen === mine) buffer.push(e.payload.slot, e.payload.packet);
      });
      if (gen !== mine) return off();
      unlisten = off;
      await invoke("controllers_relay", { on: true });
    } catch {
      /* app sem o comando (versão antiga): segue sem repasse */
    }
  }

  function stop(): RelaySend[] {
    const release = buffer.release();
    if (gen % 2 === 0) return release; // já desligado
    gen++;
    unlisten?.();
    unlisten = undefined;
    void invoke("controllers_relay", { on: false }).catch(() => {});
    return release;
  }

  return { buffer, start, stop };
}
