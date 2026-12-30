// Number, byte, dollar, duration and date formatting — parity with mac/Shared/Numbers.swift,
// Formatting.swift, and Dates.swift.
import type { HistoryRangeKey, Stats } from "./types";

export function fixed(value: number, digits: number, least = digits): string {
  return value.toLocaleString("en-US", {
    minimumFractionDigits: least,
    maximumFractionDigits: digits,
  });
}

export function number(value: number | null | undefined): string {
  return value == null ? "—" : fixed(value, 0);
}

export function compact(value: number | null | undefined, digits = 3): string {
  if (value == null) return "—";
  return value.toLocaleString("en-US", {
    notation: "compact",
    maximumSignificantDigits: digits,
  });
}

export function countLabel(count: number, singular: string): string {
  return `${number(count)} ${singular}${count === 1 ? "" : "s"}`;
}

export function outputNote({ unfinished }: Stats): string {
  return unfinished
    ? `${countLabel(unfinished, "response")} without a final output count. The real output and cost are higher.`
    : "";
}

export function dollars(value: number | null | undefined): string {
  if (value == null) return "Unpriced";
  if (value > 0 && value < 0.0005) return "<$0.001";
  return "$" + fixed(value, value >= 100 ? 0 : value >= 1 ? 2 : 3);
}

export function shortDollars(value: number): string {
  if (value <= 0) return "$0";
  if (value >= 1000) return "$" + compact(value, 3);
  return "$" + String(Number(value.toPrecision(3)));
}

export function shortBytes(value: number | null | undefined): string {
  if (value == null) return "—";
  const step = value >= 1e9 ? 3 : value >= 1e6 ? 2 : value >= 1e3 ? 1 : 0;
  return fixed(value / 1000 ** step, 1, 0) + " " + ["B", "kB", "MB", "GB"][step];
}

export function gigabytes(value: number): string {
  const gb = value / 1_073_741_824;
  return fixed(gb, gb < 10 ? 1 : 0) + " GB";
}

export function transferRate(bytesPerSec: number): string {
  if (bytesPerSec >= 1e6) {
    const mb = bytesPerSec / 1e6;
    return fixed(mb, mb < 10 ? 1 : 0) + " MB/s";
  }
  if (bytesPerSec >= 1e3) return fixed(bytesPerSec / 1e3, 0) + " kB/s";
  return fixed(bytesPerSec, 0) + " B/s";
}

export function percent(share: number | null | undefined, digits = 0): string {
  if (share == null || !Number.isFinite(share)) return "—";
  return fixed(share * 100, digits) + "%";
}

export function portion(share: number): string {
  if (share > 0 && share < 0.01) return "<1%";
  return percent(share, 0);
}

export function tierPercentage(share: number): string {
  if (share === 1) return "100%";
  if (share >= 0.9995) return ">99.9%";
  if (share < 0.0001) return "<0.01%";
  return percent(share, share < 0.01 ? 2 : 1);
}

export function minutes(count: number): string {
  if (count < 60) return `${Math.round(count)}m`;
  const h = Math.floor(count / 60);
  const m = Math.round(count % 60);
  return `${h}h ${m}m`;
}

/** A running timer: 0:45, 12:30, 2h 05m. */
export function timer(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const two = (value: number) => String(value % 60).padStart(2, "0");
  const whole = Math.floor(seconds / 60);
  return whole < 60 ? `${whole}:${two(seconds)}` : `${Math.floor(whole / 60)}h ${two(whole)}m`;
}

/** How long something took: 0.4 s, 45 s, 3.2 min, 25 min, 2h 05m. */
export function duration(ms: number): string {
  const seconds = Math.max(0, ms) / 1000;
  if (seconds < 10) return fixed(seconds, 1, 0) + " s";
  if (seconds < 90) return Math.round(seconds) + " s";
  if (seconds < 600) return fixed(seconds / 60, 1, 0) + " min";
  return seconds < 3600 ? Math.round(seconds / 60) + " min" : timer(ms);
}

/** Rounded, for sums in a narrow column: 45 s, 12 min, 1h 05m. */
export function brief(ms: number): string {
  if (ms < 59_500) return Math.round(Math.max(0, ms) / 1000) + " s";
  const whole = Math.round(ms / 60_000);
  return whole < 60 ? whole + " min" : timer(whole * 60_000);
}

export function ago(ms: number): string {
  const seconds = Math.max(0, ms) / 1000;
  if (seconds < 90) return Math.floor(seconds) + " s ago";
  if (seconds < 5400) return Math.round(seconds / 60) + " min ago";
  return fixed(seconds / 3600, 1, 0) + " h ago";
}

export const times = (ratio: number) => fixed(ratio, ratio < 10 ? 1 : 0) + "×";

/** Whole percentages that add up to 100. */
export function percentages(parts: number[]): number[] {
  const sum = parts.reduce((total, part) => total + part, 0);
  if (sum <= 0) return parts.map(() => 0);
  const exact = parts.map((part) => (100 * part) / sum);
  const whole = exact.map(Math.floor);
  const missing = 100 - whole.reduce((total, part) => total + part, 0);
  const order = exact.map((_, i) => i).sort((a, b) => exact[b] - whole[b] - (exact[a] - whole[a]));
  for (const i of order.slice(0, missing)) whole[i] += 1;
  return whole;
}

export function limitPeriod(mins: number): string {
  if (mins % 1440 === 0) return `${mins / 1440}d`;
  if (mins % 60 === 0) return `${mins / 60}h`;
  return `${mins}m`;
}

export function timeLeft(ms: number): string {
  const total = Math.floor(Math.max(0, ms) / 60_000);
  const days = Math.floor(total / 1440);
  const hours = Math.floor(total / 60) % 24;
  return days > 0 ? `${days}d ${hours}h` : hours > 0 ? `${hours}h ${total % 60}m` : `${total}m`;
}

export function clockTime(ms: number | null | undefined, seconds = true): string {
  if (ms == null) return "—";
  return new Date(ms).toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
    ...(seconds ? { second: "2-digit" } : {}),
  });
}

export function stamp(ms: number | null | undefined): string {
  if (ms == null) return "—";
  return historyDate(new Date(ms)) + " at " + clockTime(ms);
}

export const behindLabel = (behind: { name: string; until: number }[] = []) =>
  behind.map(({ name, until }) => `${name} until ${clockTime(until, false)}`).join(", ");
export const behindTime = (behind: { until: number }[] = []) =>
  behind.length ? `until ${clockTime(Math.min(...behind.map(({ until }) => until)), false)}` : "";

export function shortDay(d: Date): string {
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

export function historyDate(d: Date): string {
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
}

export function fullDay(d: Date): string {
  return d.toLocaleDateString("en-US", {
    weekday: "short",
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}

export function briefDay(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  return d.getFullYear() === now.getFullYear()
    ? shortDay(d)
    : d.toLocaleDateString("en-US", { month: "short", year: "numeric" });
}

export const isToday = (ms: number) => new Date(ms).toDateString() === new Date().toDateString();

export function exactDay(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  return d.getFullYear() === now.getFullYear() ? shortDay(d) : historyDate(d);
}

export function dateSpan(first: number, last: number): string {
  const a = new Date(first);
  const b = new Date(last);
  if (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  ) {
    return historyDate(b);
  }
  const sameYear = a.getFullYear() === b.getFullYear();
  return `${sameYear ? shortDay(a) : historyDate(a)} – ${historyDate(b)}`;
}

/** Sun 20. */
export function weekday(ms: number): string {
  const day = new Date(ms);
  return `${day.toLocaleDateString("en-US", { weekday: "short" })} ${day.getDate()}`;
}

export function midnight(d: Date): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate());
}

export function addDays(d: Date, count: number): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + count);
}

export function daysSinceMonday(d: Date): number {
  return (d.getDay() + 6) % 7;
}

export const HISTORY_RANGES: { key: HistoryRangeKey; title: string; short: string }[] = [
  { key: "24h", title: "Last 24 hours", short: "24h" },
  { key: "7d", title: "Last 7 days", short: "7d" },
  { key: "30d", title: "Last 30 days", short: "30d" },
  { key: "3mo", title: "Last 3 months", short: "3mo" },
  { key: "6mo", title: "Last 6 months", short: "6mo" },
  { key: "1yr", title: "Last year", short: "1yr" },
  { key: "2yr", title: "Last 2 years", short: "2yr" },
  { key: "5yr", title: "Last 5 years", short: "5yr" },
];

export const CALENDAR_RANGES: HistoryRangeKey[] = ["3mo", "6mo", "1yr", "2yr", "5yr"];
export const RECENT_RANGES = ["24h", "7d", "30d"] as const;

export function historyRangeTitle(key: HistoryRangeKey): string {
  return HISTORY_RANGES.find((r) => r.key === key)?.title ?? key;
}

export function historyRangeStart(key: HistoryRangeKey, throughEnd: Date): Date {
  const end = midnight(throughEnd);
  if (key === "24h") return addDays(end, -1);
  if (key === "7d") return addDays(end, -6);
  if (key === "30d") return addDays(end, -29);
  const months = key === "3mo" ? 3 : key === "6mo" ? 6 : key === "1yr" ? 12 : key === "2yr" ? 24 : 60;
  const exclusiveEnd = addDays(end, 1);
  return new Date(exclusiveEnd.getFullYear(), exclusiveEnd.getMonth() - months, exclusiveEnd.getDate());
}

export function boundaries(start: Date, until: Date, hours = false): number[] {
  const out: number[] = [];
  let d = new Date(start.getTime());
  const limit = until.getTime();
  while (d.getTime() < limit) {
    out.push(d.getTime());
    const next = hours
      ? new Date(d.getTime() + 3_600_000)
      : new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1);
    if (next.getTime() <= d.getTime()) break;
    d = next;
  }
  out.push(limit);
  return out;
}

export function rangeEdges(key: HistoryRangeKey, now: Date): number[] {
  if (key === "24h") {
    const hourStart = new Date(now.getFullYear(), now.getMonth(), now.getDate(), now.getHours()).getTime();
    const edges: number[] = [];
    for (let h = -23; h <= 1; h++) edges.push(hourStart + h * 3_600_000);
    return edges;
  }
  const today = midnight(now);
  return boundaries(historyRangeStart(key, today), addDays(today, 1));
}

export function calendarWeekEdges(edges: number[]): number[] {
  const days = edges.length - 1;
  if (days <= 0) return [];
  const nextMonday = 7 - daysSinceMonday(new Date(edges[0]));
  const out = [edges[0]];
  for (let i = nextMonday; i < days; i += 7) out.push(edges[i]);
  out.push(edges[days]);
  return out;
}

export function axisCeiling(value: number): number {
  if (value <= 0) return 1;
  const unit = 10 ** Math.floor(Math.log10(value));
  const step = [1, 1.5, 2, 2.5, 3, 4, 5, 10].find((s) => s * unit >= value) ?? 10;
  return step * unit;
}

export function quantity(s: Stats, key: string): number {
  switch (key) {
    case "Tokens":
      return s.tokens ?? 0;
    case "Input":
      return s.input ?? 0;
    case "Output":
      return s.output ?? 0;
    case "Sent":
      return s.sent;
    case "Received":
      return s.received;
    case "Sessions":
      return s.threads;
    case "Responses":
      return s.responses;
    case "Active time":
      return s.minutes;
    case "Models used":
      return s.models;
    case "First token":
      return s.ttft ?? 0;
    case "Output rate":
      return s.speed ?? 0;
    default:
      return s.bytes ?? 0;
  }
}

export function formattedStat(s: Stats, key: string): string {
  switch (key) {
    case "Bytes":
      return shortBytes(s.bytes);
    case "Sent":
      return shortBytes(s.sent);
    case "Received":
      return shortBytes(s.received);
    case "Tokens":
      return compact(s.tokens, 4);
    case "Active time":
      return minutes(s.minutes);
    case "First token":
      return s.ttft != null ? `${number(s.ttft)} ms` : "—";
    case "Output rate":
      return s.speed != null ? `${compact(Math.round(s.speed * 60), 3)} tok/min` : "—";
    default:
      return number(Math.round(quantity(s, key)));
  }
}

// Usage interval helpers (exact parity with src/activity/reports/interval.rs)
/** The length of a bar that the core sends, in milliseconds. The last one is shorter. */
const SLOT = 15 * 60_000;

/** What was used between two times: the sum of every bar that they touch, so it is that of what is drawn. */
export function usedBetween(
  slots: [number, number, number, number][],
  from: number,
  until: number,
): { tokens: number; usd: number } {
  const sum = { tokens: 0, usd: 0 };
  if (until <= from) return sum;
  const first = Math.floor(from / SLOT) * SLOT;
  const end = Math.ceil(until / SLOT) * SLOT;
  for (const [start, , tokens, usd] of slots) {
    if (start < first) continue;
    if (start >= end) break;
    sum.tokens += tokens;
    sum.usd += usd;
  }
  return sum;
}

export function intervalUsed(curve: [number, number, number][], time: number): number | null {
  if (!curve.length || time < curve[0][0]) return null;
  let lo = 0;
  let hi = curve.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (curve[mid][0] < time) lo = mid + 1;
    else hi = mid;
  }
  if (lo >= curve.length) return null;
  const b = curve[lo];
  if (lo === 0) return b[1];
  const a = curve[lo - 1];
  const span = b[0] - a[0];
  if (span <= 0) return b[1];
  const part = (time - a[0]) / span;
  return a[1] + (b[1] - a[1]) * part;
}

export function intervalDrop(
  curves: [number, number, number][][],
  from: number,
  until: number,
): number | null {
  let total: number | null = null;
  for (const curve of curves) {
    if (!curve.length) continue;
    const a = Math.max(from, curve[0][0]);
    const b = Math.min(until, curve[curve.length - 1][0]);
    if (a >= b) continue;
    const ua = intervalUsed(curve, a);
    const ub = intervalUsed(curve, b);
    if (ua != null && ub != null) {
      total = (total ?? 0) + (ub - ua);
    }
  }
  return total;
}
