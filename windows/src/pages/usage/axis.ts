import { boundaries, usedBetween, midnight } from "../../shared/format";
import type { LimitsReport, UsageAgent } from "../../shared/types";

/** One scale for every account. The menu describes the entire axis, including the time after Now. */
export interface UsageAxis {
  start: number;
  now: number;
  end: number;
  /** Minutes between two dates, and the dates. */
  tick: number;
  ticks: number[];
  /** Minutes of one bar. */
  bar: number;
  /** The report has every token since this time. */
  known: number;
}

export function usageAxis({ start: known, now, end: last }: Pick<LimitsReport, "start" | "now" | "end">, minutes: number): UsageAxis {
  const span = minutes * 60_000;
  const end = now + Math.floor((span * (last - now)) / (last - known));
  const start = end - span;
  const tick = [15, 30, 60, 120, 180, 360, 720].find((step) => step * 8 >= minutes) ?? 1440;
  const bar = minutes <= 1440 ? 15 : minutes <= 4320 ? 60 : 180;
  return { start, now, end, tick, ticks: usageEdges(start, end, tick), bar, known };
}

/** Intervals start again at each local midnight, including on days with 23 or 25 hours. */
export function usageEdges(start: number, end: number, step: number): number[] {
  const days = boundaries(midnight(new Date(start)), new Date(end));
  const edges = [start];
  const length = step * 60_000;
  for (let i = 1; i < days.length; i++) {
    const day = days[i - 1];
    const first = day + (Math.floor(Math.max(0, start - day) / length) + 1) * length;
    if (step !== 1440) for (let t = first; t < days[i]; t += length) edges.push(t);
    edges.push(days[i]);
  }
  return edges;
}

/** Match a measured interval to the same visible bar edges used to draw it. */
export function measuredBars(axis: UsageAxis, first: number, last: number): [number, number] {
  const edges = usageEdges(axis.start, axis.now, axis.bar);
  const from = edges.findLast(t => t <= first) ?? axis.start;
  const until = edges.find(t => t >= last && t > from) ?? axis.now;
  return [from, until];
}

export function usageBars(slots: UsageAgent["slots"], start: number, end: number, step = 180) {
  const edges = usageEdges(start, end, step);
  const bars: UsageAgent["slots"] = [];
  for (let i = 1; i < edges.length; i++) {
    const [from, until] = [edges[i - 1], edges[i]];
    const { tokens, usd } = usedBetween(slots, from, until);
    if (tokens || usd) bars.push([from, until - from, tokens, usd]);
  }
  return bars;
}
