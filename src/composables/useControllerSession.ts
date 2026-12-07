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
    ([isConnected]) => {
      if (isConnected) void startControllerSession(SESSION_TITLE, sessionText(status.value));
      else void stopControllerSession();
    },
    { immediate: true },
  );
}
