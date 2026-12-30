import { syncTime } from "./computers";
import { agentName, shortModelName } from "./rules";
import type { Computer, SessionRow } from "./types";

export const SESSION_COLUMNS = [
  ["session", "Session"],
  ["status", "Status"],
  ["lastCall", "Last call"],
  ["tokens", "Tokens"],
  ["bytes", "Sent / Received"],
] as const;

export interface SessionOrder {
  column: string;
  ascending: boolean;
}

export function selectSessionColumn(order: SessionOrder, column: string): SessionOrder {
  return { column, ascending: column === order.column ? !order.ascending : ["session", "status"].includes(column) };
}

/** A log that was copied to another computer is the same session there. */
export const sessionId = ({ app, thread }: Pick<SessionRow, "app" | "thread">) => `${app}/${thread}`;

/** Undefined while this computer is alone, since its name then says nothing. */
export const sessionOwner = (row: Pick<SessionRow, "origins">, computers: Computer[]) =>
  computers.length > 1 ? row.origins.map(({ name }) => name).join(" + ") : undefined;

export const hasLocalSession = (row: SessionRow) => row.origins.some(({ here }) => here);

export const sessionStatus = ({ lastStatusTime, stats, status }: SessionRow) =>
  status === "Last active" ? "Last active " + syncTime(lastStatusTime || stats.last) : status;

export const STATE_FILTERS = ["", "Attention", "Ready for input", "Working", "Ended in error"] as const;
export type StateFilter = (typeof STATE_FILTERS)[number];

/** The latest model, and how many more there were. */
export function sessionModel({ model, stats }: SessionRow): string {
  const more = stats.models - 1;
  return shortModelName(model) + (more > 0 ? ` +${more}` : "");
}

export function sessionHelp({ app, model, thread, title }: SessionRow, subagent = false): string {
  return `${title ? title + "\n" : ""}${subagent ? "Subagent" : agentName(app)} · ${model || "Unknown"}\nSession ID: ${thread}`;
}

/** Whether new calls can still come. */
export const isRunning = (row: SessionRow) => hasLocalSession(row) && row.state === "Working";
