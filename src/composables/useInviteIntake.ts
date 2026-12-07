import { readonly, ref } from "vue";
import { extractInviteLink } from "./deepLink";
import { isMobile } from "./usePlatform";

/**
 * (v0.5.1) Entrada de convites no celular: Deep Link (App Link, Universal Link ou esquema `pta1:`)
 * e leitura de QR Code pela câmera.
 *
 * O estado é do módulo (um só por app), porque o link pode chegar antes de a tela da sala existir,
 * por exemplo enquanto o usuário ainda cria a identidade. A tela de sala (FriendRoom) mostra o
 * convite recebido e só entra quando o usuário confirma.
 */
const pending = ref<string | null>(null);
const scanError = ref<string | null>(null);
const scanning = ref(false);
let listening = false;

function accept(raw: string | null | undefined): boolean {
  const link = extractInviteLink(raw);
  if (!link) return false;
  scanError.value = null;
  pending.value = link;
  return true;
}

/** Começa a ouvir Deep Links. Só faz algo no celular; chamar de novo não duplica. */
export async function startDeepLinks(): Promise<void> {
  if (!isMobile || listening) return;
  listening = true;
  try {
    const { getCurrent, onOpenUrl } = await import("@tauri-apps/plugin-deep-link");
    // App aberto pelo link (estava fechado).
    for (const url of (await getCurrent()) ?? []) if (accept(url)) break;
    await onOpenUrl((urls) => {
      for (const url of urls) if (accept(url)) break;
    });
  } catch {
    // Sem o plugin (navegador, teste): o link continua podendo ser colado à mão.
    listening = false;
  }
}

async function scanQr(): Promise<void> {
  if (scanning.value) return;
  scanning.value = true;
  scanError.value = null;
  try {
    const { checkPermissions, requestPermissions, scan, Format } = await import("@tauri-apps/plugin-barcode-scanner");
    let state = await checkPermissions();
    if (state !== "granted") state = await requestPermissions();
    if (state !== "granted") {
      scanError.value = "Sem permissão da câmera. Libere a câmera nas configurações do celular para ler o QR Code.";
      return;
    }
    const result = await scan({ windowed: false, formats: [Format.QRCode] });
    if (!accept(result.content)) scanError.value = "Este QR Code não é um convite do Play Together Anywhere.";
  } catch (e) {
    const msg = typeof e === "string" ? e : e instanceof Error ? e.message : "";
    // Cancelar a leitura não é erro.
    if (!/cancel/i.test(msg)) scanError.value = "Não foi possível ler o QR Code. Tente de novo ou cole o link.";
  } finally {
    scanning.value = false;
  }
}

export function useInviteIntake() {
  return {
    pending: readonly(pending),
    scanError: readonly(scanError),
    scanning: readonly(scanning),
    canScan: isMobile,
    scanQr,
    clear(): void {
      pending.value = null;
    },
  };
}
