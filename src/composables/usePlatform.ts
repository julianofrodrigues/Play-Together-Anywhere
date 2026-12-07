/**
 * (v0.5.1) Detecta se o app roda no celular (Android/iOS) e marca `<html data-platform>`.
 *
 * O CSS móvel (styles/mobile.css) só vale sob `html[data-platform="mobile"]`, então o Desktop
 * não muda em nada. No Desktop o atributo fica "desktop".
 */
export type Platform = "mobile" | "desktop";

export function detectPlatform(nav: Pick<Navigator, "userAgent" | "maxTouchPoints"> = navigator): Platform {
  const ua = nav.userAgent;
  if (/Android|iPhone|iPad|iPod/i.test(ua)) return "mobile";
  // iPadOS se apresenta como Mac, mas é o único "Mac" com tela de toque.
  if (/Macintosh/i.test(ua) && nav.maxTouchPoints > 1) return "mobile";
  return "desktop";
}

export const platform: Platform = detectPlatform();
export const isMobile: boolean = platform === "mobile";

export function initPlatform(): void {
  document.documentElement.dataset.platform = platform;
}
