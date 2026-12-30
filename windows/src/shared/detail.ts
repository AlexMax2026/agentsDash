// What the inspector says about the events of one turn. The page and the sheet of Sessions share it —
// parity with mac/Pages/Sessions/SessionCalls.swift and InspectorTree.swift.
import { clockTime, number } from "./format";
import type { IconName } from "./icons";
import { statusName, toolInfo } from "./rules";
import type { ActivityEvent, DetailNode, DetailResponse, EventId } from "./types";

export type Inspector = ReturnType<typeof inspectorOf>;

export function inspectorOf(data: DetailResponse) {
  const entries = new Map(data.events.map((event, i) => [event.id, { event, node: data.nodes[i] }]));
  const event = (id: EventId | null | undefined): ActivityEvent | undefined =>
    id == null ? undefined : entries.get(id)?.event;
  const node = ({ id }: ActivityEvent): DetailNode => entries.get(id)!.node;
  const children = (above: ActivityEvent) => node(above).children.flatMap((id) => event(id) ?? []);
  return {
    ...data,
    event,
    node,
    children,
    /** Its number in the records of this computer, which the log and the gateway know it by. */
    localId: ({ origin, localEvent }: ActivityEvent): EventId | undefined =>
      origin?.here ? localEvent ?? undefined : undefined,
    branch: (above: ActivityEvent) => children(above).flatMap((child) => [child, ...children(child)]),
    /** The event at the top of a chain, which has the row in the list of calls. */
    root(below: ActivityEvent): ActivityEvent {
      const parent = event(below.parent_id);
      return parent ? (event(parent.parent_id) ?? parent) : below;
    },
    terminal: data.events.find(({ kind }) => kind === "Turn"),
  };
}

/** A line of the log that is no event of the index has a negative ID. */
export const indexed = (id: EventId) => !String(id).startsWith("-");

export function turnTitle({ number: count, turn }: DetailResponse): string {
  if (count != null) return "Turn " + count;
  return turn?.startsWith("auto-compact-") ? "Compaction" : "Session events";
}

const CALLS = ["Command", "Tool call", "File tool", "Image tool"];
export const isCall = ({ kind }: ActivityEvent) => CALLS.includes(kind);

export function eventName(event: ActivityEvent): string {
  const { exit, kind, label, response_number: count } = event;
  if (count != null) return "Call " + count;
  if (kind === "Source") return label;
  if (kind === "Turn") return statusName(label);
  if (kind === "Execution" && exit) return "Execution · exit " + exit;
  return isCall(event) ? toolInfo(label).name : kind;
}

/** Below the name. A call keeps the tool as it was logged, which finds it again in the log. */
export const eventDetail = (event: ActivityEvent) => (isCall(event) ? event.label : statusName(event.label));

export function fullName(event: ActivityEvent): string {
  if (!isCall(event)) return eventName(event);
  const { action } = toolInfo(event.label);
  return action ? `${action} · ${event.label}` : event.label;
}

const ICONS: Record<string, IconName> = {
  Usage: "cube",
  Reply: "text.bubble",
  Prompt: "person",
  "Tool result": "arrow.turn.down.right",
  Execution: "terminal",
  Turn: "arrow.triangle.branch",
  Context: "slider.horizontal.3",
  Error: "exclamationmark.triangle",
};
export const eventIcon = (event: ActivityEvent): IconName =>
  ICONS[event.kind] ?? (isCall(event) ? "wrench.and.screwdriver" : "doc.text");

/** A failed command says so with its exit code, other calls with what followed them. */
export const isFailure = ({ exit, kind }: ActivityEvent) => kind === "Error" || (kind === "Execution" && Boolean(exit));

export const sourceLabel = ({ label, source_line: line, source_type: type }: ActivityEvent) =>
  (line != null ? `L${line}  ` : "") + (type ?? label);

export const preciseTime = (ms: number) => clockTime(ms) + "." + String(ms % 1000).padStart(3, "0");
export const seconds = (ms: number) => (ms / 1000).toFixed(3) + " s";
export const elapsedTime = (ms: number) =>
  ms >= 60_000 ? `${Math.floor(ms / 60_000)}m ${Math.floor(ms / 1000) % 60}s` : seconds(ms);
export const exactBytes = (bytes: number) => number(bytes) + " B";
