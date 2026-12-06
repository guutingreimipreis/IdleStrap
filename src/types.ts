import type { Appearance } from "./appearance";

export type AltOptimizationConfig = {
  enableRamTrim: boolean; ramTrimIntervalSecs: number; enableLowMemPriority: boolean;
  enableCpuCap: boolean; cpuCapPercent: number; enableEcoQos: boolean; boostOnFocus: boolean;
  enableWindowShrink: boolean; windowSize: [number, number]; enableDwmCloak: boolean;
};
export type Account = { id: number; name: string; alias: string; main: boolean; reconnect: boolean; afk: boolean; clickX: number | null; clickY: number | null; optimization?: AltOptimizationConfig };
export type Target = { place: number; job: string; vip: string; accessCode?: string; follow: number; launchData: string };
export type Game = { id: number; rootPlaceId: number; name: string; creator: { name: string }; playing: number; image: string | null };
export type Workspace = {
  tab: string; selected: number[]; input: string; job: string; target: Target | null;
  friendAccount: number | null; friendUsername: string; socialOpen: boolean;
  serverPlace: string; serverOrder: string; serverSeats: string; serverPing: string;
  compact: boolean; catalogQuery: string;
};
export type Session = { id: number; pid: number; target: Target | null; place?: number | null; status: string; seconds: number; window: boolean };
export type Settings = {
  multi: boolean; reconnect: boolean; afk: boolean; afkSeconds: number; afkKey: string; afkClick: boolean;
  clickX: number; clickY: number; rejoin: boolean; rejoinMinutes: number; keepAwake: boolean;
  renameWindows: boolean; hideNames: boolean; priority: string; version: string; safeVideo: boolean;
};
export type Snapshot = {
  accounts: Account[]; sessions: Session[]; queue: number[]; settings: Settings;
  events: { time: number; kind: string; message: string }[];
  favorites: { label: string; target: Target }[]; recent: Target[];
  recovery: string | null; can_cancel: boolean;
  appearance: Appearance;
  workspace?: Workspace;
  webhook?: { enabled: boolean; screenshot: boolean; configured: boolean };
  multi_active?: boolean;
  checkpoint?: { pending: number; opening: number; playing: number; other: number } | null;
  presets?: { label: string; accounts: number[]; target: Target }[];
  login?: { state: "idle" | "opening" | "waiting" | "checking" | "cancelling" | "saved" | "cancelled" | "failed"; message?: string; name?: string };
};
export type Devices = {
  versions: { path: string; name: string; source: string }[];
  monitors: { id: number; width: number; height: number; x: number; y: number }[];
};
export type Server = { id: string; playing: number; maxPlayers: number; ping: number | null };
export type User = { id: number; name: string; displayName: string };
export type Presence = { userPresenceType: number; placeId: number | null; gameId: string | null; lastLocation: string };
export type AccountPresence = { userId: number; userPresenceType: number; placeId: number | null; rootPlaceId: number | null };
