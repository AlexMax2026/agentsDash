// Match mac/Shared/Computers/ComputerState.swift.
import { clockTime, weekday } from "./format";
import type { Computer, PageId } from "./types";

/** This computer in a question, whatever its identifier. */
export const HERE = "here";

export const SHARED: PageId[] = ["overview", "sessions", "model", "history", "usage"];

export const othersOf = (computers: Computer[]) => computers.filter(({ here }) => !here);

/** Omit the name on single-computer setups. */
export function nameOf(computers: Computer[], id: string = HERE): string | undefined {
  if (computers.length < 2) return undefined;
  return computers.find((computer) => (id === HERE ? computer.here : computer.id === id))?.name;
}

/** Keep the distinguishing end of a hostname when the Overview toolbar is tight. */
export function compactComputerName(computers: Computer[], id: string): string {
  if (!id) return "All";
  const index = computers.findIndex(c => id === HERE ? c.here : c.id === id);
  if (index < 0) return "—";
  const name = Array.from(computers[index].name);
  const suffix = name.slice(-7).join("");
  if (computers.some((c, i) => i !== index && Array.from(c.name).slice(-7).join("") === suffix)) {
    return "PC " + (index + 1);
  }
  return name.length > 8 ? "…" + suffix : computers[index].name;
}

/** 14:30 for the last 24 hours, else with the day: Tue 23 14:30. */
export function syncTime(updated: number | null, now = Date.now()): string {
  if (updated === null) return "—";
  const day = now - updated < 86_400_000 ? "" : weekday(updated) + " ";
  return day + clockTime(updated, false);
}
