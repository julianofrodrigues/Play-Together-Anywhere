/** Espelha `PublicIdentity` em src-tauri/src/identity.rs. A chave privada nunca chega ao frontend. */
export interface PublicIdentity {
  nick: string;
  tag: string;
  displayName: string;
  publicKey: string;
  createdAt: number;
}

/** Espelha `ServerStatus` em src-tauri/src/server.rs. */
export interface ServerStatus {
  running: boolean;
  address: string | null;
  error: string | null;
}

export type ThemeId = "dark-redmagic" | "light-xbox360";

/** Espelha `PairingInfo` em src-tauri/src/server.rs. */
export interface PairingInfo {
  url: string;
  qrSvg: string;
  pin: string;
  /** Unix em milissegundos. */
  expiresAt: number;
  host: string;
  hosts: string[];
  port: number;
}

/** Espelha `LinkKind` em src-tauri/src/controllers.rs. "lan" = LAN Direta; "internet" = Internet P2P. */
export type LinkKind = "lan" | "internet";

/** Espelha `DeviceView` em src-tauri/src/controllers.rs. */
export interface ControllerDevice {
  id: string;
  name: string;
  /** "friend" = amigo aprovado pelo Nick#ID (v0.3.0). */
  method: "qr" | "code" | "friend";
  link: LinkKind;
  source: "touch" | "gamepad";
  /** "xinput" = Xbox 360 virtual; "dinput" = DualShock 4 virtual. */
  mode: "xinput" | "dinput";
  connectedAt: number;
  virtualPad: boolean;
  padError: string | null;
  xinputIndex: number | null;
  /**
   * (v0.5.5) Aviso sobre o controle virtual do slot. Hoje: o XInput do Windows estava cheio
   * (4 posições) e o jogador entrou como DualShock 4. Opcional: versões antigas não mandam.
   * (v0.5.5) Nesse caso `mode` já vem "dinput" (o modo do aparelho passou a ser D-Input).
   */
  padNote?: string | null;
  /** (v0.5.4) Os comandos deste celular vão para a transmissão que este aparelho assiste. */
  relayed?: boolean;
}

export interface PlayerSlot {
  /** 1 a 4. */
  slot: number;
  device: ControllerDevice | null;
}

/** Espelha `HubSnapshot` em src-tauri/src/controllers.rs. */
export interface ControllersSnapshot {
  slots: PlayerSlot[];
  pairing: { pin: string; expiresAt: number } | null;
  backend: "vigem" | "mock";
  /** (v0.5.5) Modo Hub do celular: o P1 é do Host e quem entra começa no P2. */
  hostSlotReserved?: boolean;
}

/** Espelha `PeerId` em src-tauri/src/auth.rs. */
export interface PeerId {
  nick: string;
  tag: string;
  publicKey: string;
}

/** Espelha `PendingView` em src-tauri/src/peers.rs: um amigo esperando "Aceitar / Recusar". */
export interface PendingRequest {
  id: number;
  nick: string;
  tag: string;
  displayName: string;
  /** Primeiros 16 caracteres da chave pública. */
  fingerprint: string;
  link: LinkKind;
  /** Unix em milissegundos. */
  since: number;
}

/** Espelha `TrustedPeer` em src-tauri/src/trust.rs. Datas em Unix, segundos. */
export interface TrustedPeer {
  id: PeerId;
  addedAt: number;
  lastSeen: number;
}

/** Espelha `KnownHost` em src-tauri/src/trust.rs. */
export interface KnownHost {
  id: PeerId;
  lastSeen: number;
}

/** Espelha `PeersSnapshot` em src-tauri/src/peers.rs. */
export interface PeersSnapshot {
  pending: PendingRequest[];
  invites: { hint: string; expiresAt: number; internet: boolean }[];
  trusted: TrustedPeer[];
}

/** Espelha `InviteInfo` em src-tauri/src/peers.rs. */
export interface InviteInfo {
  link: string;
  qrSvg: string | null;
  /**
   * (v0.5.4) "full" = o QR Code vale para rede local e Internet; "lan" = para caber no QR Code
   * a oferta da Internet ficou de fora (o link copiado continua completo).
   */
  qrScope?: "full" | "lan";
  hint: string;
  expiresAt: number;
  /** O convite permite conexão pela Internet (tem oferta WebRTC). */
  internet: boolean;
  /** O PC tem TURN configurado em network.json. */
  turn: boolean;
}

export type FriendPhase =
  | "idle"
  | "discovering"
  | "connecting"
  | "awaitingHost"
  | "waitingApproval"
  | "connected"
  | "rejected"
  | "error"
  | "ended";

/** Espelha `LinkView` em src-tauri/src/stream/mod.rs: um par autenticado com quem dá para transmitir. */
export interface StreamLink {
  id: number;
  peer: string;
  fingerprint: string;
  route: LinkKind;
  /** "host" = o par entrou na sua sala; "guest" = você entrou na sala dele. */
  role: "host" | "guest";
  /** (v0.6.0) É uma TV (página /tv) e a rota dela. `null`/ausente = amigo. */
  tv?: TvRoute | null;
}

/** (v0.6.0) Espelha `TvRoute` em src-tauri/src/stream/mod.rs. */
export type TvRoute = "webrtc" | "mse";

/** (v0.6.0) Espelha `AudioChoice` em src-tauri/src/stream/audio_target.rs. */
export type AudioChoice =
  | { kind: "system" }
  | { kind: "window" }
  | { kind: "app"; exe: string }
  | { kind: "exclude"; apps: string[] };

/** (v0.6.0) Espelha `PendingTv` em src-tauri/src/tv.rs: uma TV pedindo para assistir. */
export interface PendingTv {
  id: number;
  name: string;
  code: string;
  address: string;
  route: TvRoute;
}

/** (v0.6.0) Espelha `ConnectedTv` em src-tauri/src/tv.rs. */
export interface ConnectedTv {
  id: number;
  name: string;
  address: string;
  route: TvRoute;
  linkId: number;
}

/** (v0.6.0) Espelha `TvSnapshot` em src-tauri/src/tv.rs. */
export interface TvSnapshot {
  pending: PendingTv[];
  tvs: ConnectedTv[];
}

/** (v0.6.0) Espelha `TvInfo` em src-tauri/src/tv.rs. */
export interface TvInfo {
  urls: string[];
  snapshot: TvSnapshot;
}

/** Espelha `ViewerView` em src-tauri/src/stream/mod.rs: um amigo na sua transmissão. */
export interface StreamViewer {
  linkId: number;
  peer: string;
  route: LinkKind;
  /** "left" = saiu, recusou ou caiu; pode voltar enquanto a transmissão durar. */
  phase: "invited" | "connecting" | "watching" | "left";
  note: string | null;
  /** (v0.5.3) Limite de taxa pedido por este amigo (perfil do Remote Play), em bit/s. */
  maxBitrate?: number | null;
  /** (v0.5.4) Limite automático pela perda que a rede deste amigo relata, em bit/s. */
  autoBitrate?: number | null;
  /** (v0.5.4) Largura máxima de imagem pedida por este amigo (tela do celular), em pixels. */
  maxWidth?: number | null;
}

/** Espelha `OutgoingView` em src-tauri/src/stream/mod.rs: a sua transmissão. */
export interface StreamOutgoing {
  sid: number;
  /** "Tela inteira" ou o título da janela. */
  source: string;
  phase: "preparing" | "live";
  encoder: string | null;
  hardware: boolean | null;
  width: number | null;
  height: number | null;
  warning: string | null;
  /** Taxa de vídeo por amigo, em bit/s. */
  bitrate: number;
  viewers: StreamViewer[];
  /** (v0.5.5) A fonte é a tela deste celular. Opcional: o backend antigo não manda. */
  device?: boolean;
  /** (v0.5.5) O mouse de quem assiste pode tocar a tela deste celular. */
  touchControl?: boolean;
  /** (v0.5.5) Qualidade: automática, rede local ou Internet. */
  profile?: RouteProfile;
  /** (v0.6.0) De onde vem o som ("Só o som de Jogo.exe"). */
  audio?: string;
  /** (v0.6.0) Estado atual do som (app excluído encontrado, ou por que está mudo). */
  audioNote?: string | null;
}

/** Espelha `RouteProfile` em src-tauri/src/stream/mod.rs. */
export type RouteProfile = "auto" | "lan" | "internet";

/** Espelha `HubMobileStatus` em src-tauri/src/pad_touch.rs. */
export interface HubMobileStatus {
  /** Este aparelho sabe executar toques (celular com o executor nativo). */
  available: boolean;
  /** O P1 é do celular Host: quem entra começa no P2. */
  hostSlot: boolean;
  /** Botões e analógicos dos outros jogadores viram toques nesta tela. */
  padTouch: boolean;
}

/** Espelha `IncomingView` em src-tauri/src/stream/mod.rs: um amigo transmitindo para você. */
export interface StreamIncoming {
  linkId: number;
  sid: number;
  peer: string;
  route: LinkKind;
  /** "left" = você saiu ou recusou; dá para voltar. */
  phase: "offered" | "watching" | "left";
  /** Resposta a "Voltar à transmissão": o player abre sozinho. */
  rejoin: boolean;
  /** Muda a cada oferta nova. */
  offer: number;
}

/** Espelha `WindowInfo` em src-tauri/src/stream/mod.rs. */
export interface StreamWindow {
  id: number;
  title: string;
  process: string;
  width: number;
  height: number;
  minimized: boolean;
}

/** Espelha `SourceList` em src-tauri/src/stream/mod.rs. */
export interface StreamSources {
  canCaptureWindows: boolean;
  windows: StreamWindow[];
}

/** Espelha `CaptureSource` em src-tauri/src/stream/media.rs. */
export type CaptureSource = { kind: "monitor" } | { kind: "window"; id: number } | { kind: "device" };

/** Espelha `StreamSnapshot` em src-tauri/src/stream/mod.rs. */
export interface StreamSnapshot {
  canSend: boolean;
  links: StreamLink[];
  outgoing: StreamOutgoing | null;
  incoming: StreamIncoming | null;
  notice: string | null;
}

/** Espelha `ViewerOffer` em src-tauri/src/stream/mod.rs. */
export interface ViewerOffer {
  sid: number;
  sdp: string;
  peer: string;
  route: LinkKind;
  iceServers: { urls: string[]; username?: string; credential?: string }[];
}

/** (v0.5.6) Espelha `PadLinkStatus` em src-tauri/src/pad_link.rs (modo controle direto). */
export interface PadLinkStatus {
  phase: "idle" | "connecting" | "connected" | "reconnecting" | "error" | "ended";
  /** Endereço do PC (`192.168.0.10`). */
  host: string | null;
  slot: number | null;
  message: string | null;
  forcedDinput: boolean;
  modeNotice: number;
}

/** Espelha `ClientStatus` em src-tauri/src/friend.rs. */
export interface FriendStatus {
  phase: FriendPhase;
  route: LinkKind | null;
  host: string | null;
  slot: number | null;
  message: string | null;
  answerCode: string | null;
  /** (v0.5.5) O PC da sala pôs este aparelho em D-Input (XInput do Windows cheio). */
  forcedDinput?: boolean;
  /** (v0.5.5) Muda a cada aviso de modo do PC (veja `useFriend.ts`). */
  modeNotice?: number;
}
