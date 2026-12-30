// A session is its main agent with all its subagents. Every total of a session counts both.
import { compact, countLabel, number, percent } from "../../shared/format";
import { agentName } from "../../shared/rules";
import { sessionId } from "../../shared/sessions";
import type { Point, Report, SessionRow, Stats } from "../../shared/types";

export interface Family {
  id: string;
  root: SessionRow;
  /** Largest first. */
  subagents: SessionRow[];
  /** The root with all its subagents. */
  stats: Stats;
}

/** What the summary shows of a family. A session without subagents and a subagent are always whole. */
export type Part = "all" | "main" | "subagents";

/** The split band and the Subagents table name this many subagents. The rest share one segment or wait for "Show all". */
export const NAMED_SUBAGENTS = 12;
/** A subagent segment narrower than this share of the session joins the rest. */
export const LEAST_SEGMENT = 0.012;

export const sessionName = (row: SessionRow) => row.title || row.project || agentName(row.app);
export const subagentName = (row: SessionRow) => row.title || "Subagent " + row.thread.slice(-4);
export const share = (part: number | null | undefined, whole: number | null | undefined) =>
  whole ? (part ?? 0) / whole : 0;

export function familiesOf({ groups, threads }: Report): Family[] {
  return groups.map(({ root, subagents, stats }) => {
    const rows = subagents.map((i) => threads[i]);
    return {
      id: sessionId(threads[root]),
      root: threads[root],
      subagents: rows,
      stats: stats ?? [threads[root], ...rows].reduce((sum, row) => add(sum, row.stats), EMPTY),
    };
  });
}

export function familyOf(families: Family[], row: SessionRow): Family | undefined {
  return families.find((family) => family.root === row || family.subagents.includes(row));
}

export function splitHelp({ root, subagents, stats }: Family): string {
  const whole = stats.tokens ?? 0;
  const own = root.stats.tokens ?? 0;
  return `${number(whole)} tokens in all\nMain agent ${compact(own, 4)} · ${percent(share(own, whole), 1)}\n` +
    `${countLabel(subagents.length, "subagent")} ${compact(whole - own, 4)} · ${percent(share(whole - own, whole), 1)}`;
}

/** Minutes at work of the root and of its subagents, which may overlap in time. */
export function agentMinutes({ root, subagents }: Family) {
  const main = root.stats.minutes;
  const rest = subagents.reduce((sum, row) => sum + row.stats.minutes, 0);
  return { main, rest, all: main + rest };
}

const EMPTY: Stats = {
  events: 0, threads: 0, models: 0, minutes: 0, sent: 0, received: 0, responses: 0, missing: 0, tools: 0, mix: [],
  bytes: null, input: null, output: null, cached: null, written: null, tokens: null, first: null, last: null, ttft: null,
  speed: null,
};

const SUMS = ["events", "threads", "minutes", "sent", "received", "responses", "missing", "tools"] as const;
const KNOWN = ["bytes", "input", "output", "cached", "written", "tokens"] as const;

/** The sum of two parts. Only the client adds rows, when an older report has no family total. */
function add(a: Stats, b: Stats): Stats {
  const sum = { ...a };
  for (const key of SUMS) sum[key] = a[key] + b[key];
  for (const key of KNOWN) sum[key] = a[key] == null && b[key] == null ? null : (a[key] ?? 0) + (b[key] ?? 0);
  sum.mix = Array.from({ length: Math.max(a.mix.length, b.mix.length) }, (_, i) => (a.mix[i] ?? 0) + (b.mix[i] ?? 0));
  sum.models = Math.max(a.models, b.models);
  sum.first = a.first == null ? b.first : b.first == null ? a.first : Math.min(a.first, b.first);
  sum.last = a.last == null ? b.last : b.last == null ? a.last : Math.max(a.last, b.last);
  if (a.estimate || b.estimate) {
    const [x, y] = [a.estimate, b.estimate];
    sum.estimate = {
      input: (x?.input ?? 0) + (y?.input ?? 0),
      output: (x?.output ?? 0) + (y?.output ?? 0),
      priced: (x?.priced ?? 0) + (y?.priced ?? 0),
    };
  }
  return sum;
}

/** The whole minus a part: the main agent is the family minus its subagents. Times stay those of the whole. */
export function without(whole: Stats, part: Stats | null | undefined): Stats {
  if (!part) return whole;
  const rest = { ...whole };
  for (const key of SUMS) rest[key] = Math.max(0, whole[key] - part[key]);
  for (const key of KNOWN) rest[key] = whole[key] == null ? null : Math.max(0, whole[key]! - (part[key] ?? 0));
  rest.mix = whole.mix.map((value, i) => Math.max(0, value - (part.mix[i] ?? 0)));
  if (whole.estimate) {
    const cost = part.estimate;
    rest.estimate = {
      input: Math.max(0, whole.estimate.input - (cost?.input ?? 0)),
      output: Math.max(0, whole.estimate.output - (cost?.output ?? 0)),
      priced: Math.max(0, whole.estimate.priced - (cost?.priced ?? 0)),
    };
  }
  return rest;
}

export function partOf(report: Report, part: Part): { points: Point[]; total: Stats } {
  const { points, total, subagents } = report;
  if (!subagents || part === "all") return { points, total };
  // Keep empty subagent intervals on the whole session's time axis.
  const byStart = new Map(subagents.points.map(point => [point.start, point.stats]));
  if (part === "subagents") return {
    points: points.map(point => ({ ...point, stats: byStart.get(point.start) ?? EMPTY })),
    total: subagents.total,
  };
  return {
    points: points.map(point => ({ ...point, stats: without(point.stats, byStart.get(point.start)) })),
    total: without(total, subagents.total),
  };
}

/** Input tokens that were neither read from a cache nor written to it, or null where a client does not tell. */
export function uncachedOf({ input, cached, written }: Stats): number | null {
  if (input == null || cached == null || written == null) return null;
  const rest = input - cached - written;
  return rest >= 0 ? rest : null;
}
