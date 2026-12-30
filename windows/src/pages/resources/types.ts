import type { ViewSelection } from "../../shared/state";

export type ResourceTab = ViewSelection["resourceTab"];
export type Kind = "ready" | "review" | "protected";
export interface ListenerBinding {
  id: string;
  address: string;
  port: number;
}
export type Request =
  | { action: "scan" | "storage" }
  | { action: "clean" | "cleanStorage"; ids: string[] }
  | { action: "stop"; ids: string[]; bindings: ListenerBinding[] }
  | { action: "protect"; id: string; enabled: boolean }
  | { action: "configure"; prefs: Prefs; restart?: boolean };

export interface Prefs {
  wake: "off" | "auto" | "until" | "timer";
  acOnly: boolean;
  displaySleep: boolean;
  grace: number;
  duration: number;
  background: boolean;
  interval: number;
  postTask: boolean;
  idle: number;
  browsers: boolean;
  devices: boolean;
  alerts: boolean;
  threshold: number;
  disk: number;
  pressure: "Warning" | "Critical";
  commit: number;
}

export interface Status {
  working: number;
  plugged: boolean | null;
  awake: boolean;
  wakeLabel: string;
  commit: number | null;
  alerts: string[];
  remaining: number;
  lastCheck: number;
}

// The core reports decimal megabytes, CPU in percent, idle in minutes and Unix times in seconds.
export interface Item {
  id: string;
  kind: Kind;
  name: string;
  type: string;
  reason: string;
  project: string;
  mb: number;
}

export interface Entry extends Item {
  tool: string;
  pid: number | null;
  count: number;
  agent: string;
  session: string;
  cpu: number | null;
  idle: number | null;
  personal: boolean;
  port: number | null;
}

export interface Port extends Entry {
  address: string;
  conflict: boolean;
}

interface Result {
  diskFree: number | null;
  diskTotal: number | null;
  warnings: string[];
  message: string;
}

export interface Snapshot extends Result {
  scanned: number;
  rows: Entry[];
  ports: Port[];
  ranks: { name: string; mb: number }[];
  total: number | null;
  available: number | null;
  prefs: Prefs;
  status: Status;
  eligible: string[];
  history: { time: number; title: string; detail: string }[];
}

export interface Artifact extends Item {
  path: string;
  days: number;
}

export interface Inventory extends Result {
  rows: Artifact[];
  history?: Snapshot["history"];
  findings: { id: string; title: string; name: string; project: string; path: string; advice: string }[];
}

export interface ResourceActions {
  snapshot: Snapshot;
  busy: boolean;
  request: (request: Request) => void;
  navigate: (tab: ResourceTab, id?: string) => void;
  selection: { picked?: Set<string>; change: (picked: Set<string>) => void };
  jump?: string;
}
