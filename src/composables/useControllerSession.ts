import { watch, type Ref } from "vue";
import type { FriendStatus } from "../types";
import { isMobile } from "./usePlatform";
import { startControllerSession, stopControllerSession, watchNativePads } from "./useNativePad";

export const SESSION_TITLE = "Controle Ativo - Play Together Anywhere";

/** Texto da notificação persistente, por exemplo "P2 na sala de Ana#4821". */
export function sessionText(status: FriendStatus | null): string {
  const slot = status?.slot ? `P${status.slot}` : "Jogador";
  return status?.host ? `${slot} na sala de ${status.host}` : `${slot} conectado`;
}

/**
 * (v0.5.2) Sessão de controle do celular, ligada à conexão com a sala (não à tela aberta):
 * enquanto o celular estiver na sala de um amigo, a manete física é lida pelo código nativo e,
 * no Android, o Foreground Service mantém tudo funcionando com a tela bloqueada. Ao sair da sala,
 * tudo é desligado. No Desktop não faz nada.
 */
export function useControllerSession(
  status: Readonly<Ref<FriendStatus | null>>,
  connected: Readonly<Ref<boolean>>,
): void {
  if (!isMobile) return;
  void watchNativePads();
  watch(
    () => [connected.value, status.value?.slot ?? null, status.value?.host ?? null] as const,
    ([isConnected]) => holdControllerSession("friend", isConnected, sessionText(status.value)),
    { immediate: true },
  );
}

/**
 * (v0.5.6) Quem está usando a sessão de controle: a sala de um amigo (`friend`) e o modo controle
 * direto (`pad-link`). A sessão abre com o primeiro e só fecha quando nenhum dos dois precisa dela,
 * para um não desligar o Foreground Service do outro.
 */
const holders = new Map<string, string>();

export function holdControllerSession(owner: string, on: boolean, text: string): void {
  if (!isMobile) return;
  if (on) holders.set(owner, text);
  else holders.delete(owner);
  if (holders.size > 0) {
    // Abre ou só atualiza o texto da notificação (o último dono que mudou).
    void startControllerSession(SESSION_TITLE, on ? text : [...holders.values()].pop() ?? text);
  } else {
    // Igual a antes: ninguém precisa mais, a sessão fecha.
    void stopControllerSession();
  }
}
