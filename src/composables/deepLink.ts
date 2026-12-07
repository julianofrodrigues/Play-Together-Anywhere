/**
 * (v0.5.1) Leitura de convites que chegam por Deep Link ou por QR Code no celular.
 *
 * Funções puras, sem Tauri nem DOM, para serem testadas em Node (tests/deep-link.test.mjs).
 *
 * Formas aceitas (todas acabam no mesmo `pta1:<base64url>` que o backend já entende):
 *  - `pta1:<payload>`, o texto do QR Code e do link copiado;
 *  - `pta1://<payload>`, como alguns sistemas reescrevem o esquema;
 *  - `https://<host de convites>/join/<payload>`, App Link (Android) e Universal Link (iOS).
 *
 * A validade real (assinatura, prazo, uso único) continua sendo conferida só pelo backend (invite.rs).
 */

/** Prefixo do convite de amigo; igual a `PREFIX` em src-tauri/src/invite.rs. */
export const INVITE_PREFIX = "pta1:";
/** Esquema registrado no sistema; é o prefixo sem os dois pontos. */
export const INVITE_SCHEME = "pta1";
/** Mesmo limite de `MAX_LINK_LEN` em invite.rs. */
export const MAX_INVITE_LEN = 16 * 1024;
/**
 * Domínio dos App Links / Universal Links. Precisa ser o mesmo de
 * `plugins.deep-link.mobile[].host` em src-tauri/tauri.conf.json.
 */
export const INVITE_WEB_HOST = "links.playtogetheranywhere.app";
/** Caminho dos convites no domínio acima. */
export const INVITE_WEB_PATH = "/join/";

const BASE64URL = /^[A-Za-z0-9_-]+$/;

function fromPayload(payload: string): string | null {
  if (!payload || !BASE64URL.test(payload)) return null;
  const link = INVITE_PREFIX + payload;
  return link.length <= MAX_INVITE_LEN ? link : null;
}

/** Devolve o link `pta1:…` contido em `raw`, ou `null` se não for um convite. */
export function extractInviteLink(raw: string | null | undefined): string | null {
  const text = (raw ?? "").trim();
  if (!text || text.length > MAX_INVITE_LEN + 256) return null;

  // O esquema não diferencia maiúsculas; o conteúdo em base64url diferencia.
  if (text.slice(0, INVITE_PREFIX.length).toLowerCase() === INVITE_PREFIX) {
    let payload = text.slice(INVITE_PREFIX.length);
    if (payload.startsWith("//")) payload = payload.slice(2);
    return fromPayload(payload.replace(/\/+$/, ""));
  }

  let url: URL;
  try {
    url = new URL(text);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" || url.hostname.toLowerCase() !== INVITE_WEB_HOST) return null;
  if (!url.pathname.startsWith(INVITE_WEB_PATH)) return null;
  return fromPayload(url.pathname.slice(INVITE_WEB_PATH.length).replace(/\/+$/, ""));
}

/** Nome do dono da sala (`Nick#0000`) lido do link, só para mostrar antes de entrar. */
export function inviteHostName(link: string): string | null {
  if (!link.startsWith(INVITE_PREFIX)) return null;
  try {
    let b64 = link.slice(INVITE_PREFIX.length).replace(/-/g, "+").replace(/_/g, "/");
    while (b64.length % 4) b64 += "=";
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const data = JSON.parse(new TextDecoder().decode(bytes)) as { h?: { nick?: unknown; tag?: unknown } };
    const { nick, tag } = data.h ?? {};
    return typeof nick === "string" && typeof tag === "string" ? `${nick}#${tag}` : null;
  } catch {
    return null;
  }
}
