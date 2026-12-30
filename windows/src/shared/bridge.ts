// Transport layer between the React UI and the Rust core.
import type { BodyChunk, EventId, FlowPage, HostState, LimitsReport, PcReading, TraceRequest } from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauri(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

// Preserve the exact decimal representation of event IDs in both desktop and CLI replies.
// They also occur in arrays (rows and children), not just in fields named "id".
export function parseReply<T>(args: string[], text: string): T {
  if (args[0] !== "detail" && !(args[0] === "hub" && args[1] === "flows")) {
    return JSON.parse(text);
  }
  return JSON.parse(text, (_key, value, context?: { source: string }) => {
    if (typeof value !== "number") return value;
    if (!Number.isSafeInteger(value) && Number.isInteger(value)) {
      if (!context?.source) throw new Error("Update WebView2 to read 64-bit session identifiers.");
      return context.source;
    }
    return value;
  });
}

/** The digits of an event key. A number that JavaScript cannot hold has more. */
const KEY = 14;

/** Rust expects an integer token. Never round-trip an ID through Number. */
function integer(id: EventId): string {
  if (!/^(0|[1-9][0-9]*)$/.test(String(id))) throw new Error("Invalid event identifier.");
  return String(id);
}

export function traceJSON(trace: TraceRequest): string {
  const { anchor, ...rest } = trace;
  if (anchor == null) return JSON.stringify(rest);
  // A key of the shared history is text, even one that has only digits. A longer text is a local number.
  const place = typeof anchor === "string" && anchor.length <= KEY ? JSON.stringify(anchor) : integer(anchor);
  return `{"anchor":${place},${JSON.stringify(rest).slice(1)}`;
}

export async function dispatch<T = unknown>(args: string[], stdin?: string): Promise<T> {
  return parseReply<T>(args, await tauriInvoke<string>("dispatch_query", { args, stdin: stdin ?? null }));
}

export async function hub<T = unknown>(op: string, payload?: unknown): Promise<T> {
  const stdin = payload === undefined ? undefined : JSON.stringify(payload);
  return dispatch<T>(["hub", op], stdin);
}

export const flowsOf = (event: EventId) =>
  dispatch<FlowPage>(["hub", "flows"], `{"event":${integer(event)}}`);

export const readBody = (id: EventId, side: "Up" | "Down" | "Event", offset: number) =>
  dispatch<BodyChunk>(["hub", "body"], `{"id":${integer(id)},"side":"${side}","offset":${offset}}`);

export async function getHostState(): Promise<{ state: HostState | null; fatal: string | null }> {
  return tauriInvoke<{ state: HostState | null; fatal: string | null }>("host_state");
}

export async function hostSend<T = unknown>(op: string, data?: unknown): Promise<T> {
  return tauriInvoke<T>("host_send", { op, data: data ?? {} });
}

export async function getPcReadings(after: number): Promise<PcReading[]> {
  if (!isTauri()) return [];
  const res = await tauriInvoke<{ readings?: PcReading[] }>("host_readings", { after });
  return res?.readings ?? [];
}

export async function readUsage(): Promise<LimitsReport> {
  return tauriInvoke<LimitsReport>("usage_read");
}

export async function resolveRules(
  models: string[],
  tools: string[],
  statuses: string[],
): Promise<{
  models: Record<string, { family: string | null; short: string; tier: string; tone: string }>;
  tools: Record<string, { action: string | null; name: string; noun: string }>;
  statuses: Record<string, string>;
}> {
  return dispatch(["rules"], JSON.stringify({ models, tools, statuses }));
}

export async function resourceRequest<T>(request: unknown): Promise<T> {
  if (!isTauri()) throw new Error("Open the Windows desktop app to manage resources.");
  return JSON.parse(await tauriInvoke<string>("resource_request", { request })) as T;
}

export async function startupSettings(): Promise<void> {
  await tauriInvoke<void>("startup_settings");
}

/** Windows asks for an administrator first. False when the user declines. */
export async function allowConnections(): Promise<boolean> {
  return tauriInvoke<boolean>("allow_connections");
}

/** The session whose calls are on screen. Paired computers send its new ones sooner. */
export async function watchSession(session: string | null): Promise<void> {
  if (!isTauri()) return;
  await tauriInvoke<void>("watch_session", { session });
}

export async function chooseBackupPath(directory: boolean): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  return open({ directory, multiple: false, title: directory ? "Backup location" : "Take over a backup" });
}

export async function getAutostart(): Promise<boolean> {
  if (!isTauri()) return false;
  return tauriInvoke<boolean>("autostart_get");
}

export async function setAutostart(enabled: boolean): Promise<void> {
  if (!isTauri()) return;
  await tauriInvoke<void>("autostart_set", { enabled });
}

export async function getCli(): Promise<string | null> {
  if (!isTauri()) return null;
  return tauriInvoke<string | null>("cli_path");
}

export async function quitApp(now = false): Promise<void> {
  if (!isTauri()) return;
  await tauriInvoke<void>("quit_app", { now });
}

export async function pickExportDestination(defaultName: string): Promise<string | null> {
  if (!isTauri()) return null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  const result = await save({
    defaultPath: defaultName,
    filters: [{ name: "JSON", extensions: ["json"] }],
  });
  return typeof result === "string" ? result : null;
}

export async function exportRequests(scope: string, destination: string): Promise<number> {
  return tauriInvoke<number>("export_requests", { scope, destination });
}

export async function cancelExport(): Promise<void> {
  if (!isTauri()) return;
  await tauriInvoke<void>("cancel_export");
}

export async function openExternal(url: string): Promise<void> {
  if (isTauri()) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

export async function setWindowTheme(theme: "Dark" | "Light"): Promise<void> {
  if (!isTauri()) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  await getCurrentWindow().setTheme(theme === "Dark" ? "dark" : "light");
}

/** Closing hides the window while keeping the app running in the system tray. */
export async function controlWindow(
  action: "minimize" | "toggleMaximize" | "close" | "startDragging",
): Promise<void> {
  if (!isTauri()) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  await getCurrentWindow()[action]();
}

export async function followMaximized(show: (maximized: boolean) => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const current = getCurrentWindow();
  const read = () => void current.isMaximized().then(show);
  read();
  return current.onResized(read);
}

export async function listenEvent<T>(name: string, handler: (payload: T) => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<T>(name, (event) => handler(event.payload));
}

export async function saveAnnual(png: ArrayBuffer, name: string): Promise<boolean> {
  if (isTauri()) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<boolean>("save_annual", new Uint8Array(png), { headers: { "x-annual-name": name } });
  }
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([png], { type: "image/png" }));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
  return true;
}
