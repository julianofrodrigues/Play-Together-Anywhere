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

/** Espelha `DeviceView` em src-tauri/src/controllers.rs. */
export interface ControllerDevice {
  id: string;
  name: string;
  method: "qr" | "code";
  source: "touch" | "gamepad";
  /** "xinput" = Xbox 360 virtual; "dinput" = DualShock 4 virtual. */
  mode: "xinput" | "dinput";
  connectedAt: number;
  virtualPad: boolean;
  padError: string | null;
  xinputIndex: number | null;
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
}
