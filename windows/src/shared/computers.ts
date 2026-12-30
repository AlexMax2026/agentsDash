// The computers whose history is here. The same as in mac/Shared/Computers/ComputerState.swift.
import { clockTime, weekday } from "./format";
import type { Computer, PageId } from "./types";

/** This computer in a question, whatever its identifier. */
export const HERE = "here";

/** The pages that can show the statistics of every computer. */
export const SHARED: PageId[] = ["overview", "sessions", "model", "history", "usage"];

export const othersOf = (computers: Computer[]) => computers.filter(({ here }) => !here);

/** The name of a computer, or of this one without an identifier. Undefined while this one is alone. */
export function nameOf(computers: Computer[], id: string = HERE): string | undefined {
  if (computers.length < 2) return undefined;
  return computers.find((computer) => (id === HERE ? computer.here : computer.id === id))?.name;
}

/** 14:30 for the last 24 hours, else with the day: Tue 23 14:30. */
export function syncTime(updated: number | null, now = Date.now()): string {
  if (updated === null) return "—";
  const day = now - updated < 86_400_000 ? "" : weekday(updated) + " ";
  return day + clockTime(updated, false);
}
