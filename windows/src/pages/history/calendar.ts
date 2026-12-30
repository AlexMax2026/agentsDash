// Names, colors, and orders History chart counts from the core.
// Parity with ActivityCalendar.swift, Breakdown.swift and UsageBars.swift in mac/Pages/History.
import {
  compact,
  countLabel,
  historyDate,
  minutes,
  number,
  percent,
  quantity,
  shortBytes,
  shortDay,
} from "../../shared/format";
import type { IconName } from "../../shared/icons";
import { agentMarkUrl, familyLogoUrl, TONE_ORDER, toneColor } from "../../shared/logos";
import { SHARED_NOTE } from "../../shared/models";
import { agentName, agentTone, modelInfo, shortModelName } from "../../shared/rules";
import type { HistoryOrder, ViewSelection } from "../../shared/state";
import type {
  Breakdown,
  DayChart,
  DayChartSeries,
  ModelFamily,
  SeriesTone,
  UsageChart,
} from "../../shared/types";

export type Metric = ViewSelection["historyMetric"];

interface MetricRule {
  title: string;
  icon: IconName;
  tint: string;
  /** Its name in the charts of the core. */
  chart: string;
  text: (amount: number) => string;
}

export const METRICS: Record<Metric, MetricRule> = {
  Bytes: { title: "Logged content", icon: "arrow.up.arrow.down", tint: "aqua", chart: "bytes", text: shortBytes },
  Tokens: { title: "Tokens", icon: "shippingbox", tint: "mauve", chart: "tokens", text: (amount) => compact(amount, 4) },
  "Active time": { title: "Active time", icon: "clock", tint: "peach", chart: "minutes", text: minutes },
  Sessions: {
    title: "Sessions",
    icon: "point.3.connected.trianglepath.dotted",
    tint: "gold",
    chart: "sessions",
    text: number,
  },
  "Models used": { title: "Models used", icon: "square.stack.3d.up", tint: "sky", chart: "models", text: number },
};

/** The hours of a day have no count of distinct models. The calendar keeps its choice until the user is back. */
export function hourlyMetric({ historyMetric, historySegment }: ViewSelection): Metric | "Sent" | "Received" {
  const metric = historyMetric === "Models used" ? "Bytes" : historyMetric;
  return metric === "Bytes" && historySegment !== "Total" ? historySegment : metric;
}

export type Span = [start: number, end: number];

export const spans = (edges: number[]) => edges.slice(1).map((end, i): Span => [edges[i], end]);
export const overlap = (a: Span | null, b: Span) => a !== null && a[0] < b[1] && a[1] > b[0];

/** Dates of more than a year need their year. */
export const rangeDate = (ms: number, long: boolean) => (long ? historyDate : shortDay)(new Date(ms));

export interface AxisLabel {
  column: number;
  text: string;
}

/**
 * The first column of each month. More than a year of weeks only has room for every third month, and more than two
 * years for every sixth. `lead` is how many days of the first column are before the calendar.
 */
export function monthLabels(intervals: Span[], lead = 0, rows = 1): AxisLabel[] {
  const columns = Math.ceil((intervals.length + lead) / rows);
  return intervals.flatMap(([start, end], i) => {
    const [first, last] = [new Date(start), new Date(end - 1)];
    const month = last.getMonth();
    const opens = first.getDate() === 1 || first.getMonth() !== month;
    const column = Math.floor((i + lead) / rows);
    const name = (part: Intl.DateTimeFormatOptions) => [{ column, text: last.toLocaleDateString("en-US", part) }];
    if (columns <= 54) {
      // The rest of a month at the start is named if the next name leaves room for it.
      return opens || (!i && (first.getDate() < 19 || columns < 15)) ? name({ month: "short" }) : [];
    }
    if (!opens || month % (columns > 106 ? 6 : 3)) return [];
    return name(month ? { month: "short" } : { year: "numeric" });
  });
}

/** What leads a day: one agent or model, several with the same amount, or without an amount every model of the day. */
export interface Leaders {
  names: string[];
  tones: SeriesTone[];
  amount: number | null;
}

export function leadersOf({ amounts, leaders, names, series }: DayChart): (Leaders | null)[] {
  const tones = new Map(series.flatMap(({ tone, versions }) => versions.map(([name]) => [name, tone] as const)));
  return leaders.map((places, day) =>
    places.length
      ? {
          names: places.map((place) => names[place]),
          tones: places.map((place) => tones.get(place) ?? "neutral"),
          amount: amounts[day],
        }
      : null,
  );
}

export const leads = ({ versions }: DayChartSeries, places: number[]) =>
  versions.some(([place]) => places.includes(place));

/** Claude 3  ·  GPT 2 */
export function familySummary(names: string[]): string {
  const counts = new Map<string, number>();
  for (const name of names) {
    const family = modelInfo(name).family ?? name;
    counts.set(family, (counts.get(family) ?? 0) + 1);
  }
  return [...counts].map(([family, count]) => `${family} ${number(count)}`).join("  ·  ");
}

/** An agent, a tier such as Opus or a maker such as Claude. The core leaves the name of an unknown one empty. */
const seriesName = (name: string, byApp: boolean) => (byApp ? agentName(name) : name || "Unknown");

/** Opus led 79 days  ·  Opus 5.5 on 70 days, Opus 5 on 8 */
export function tallySummary({ days, family, name, versions }: DayChartSeries, names: string[], byApp: boolean, verb: string) {
  const total = `${seriesName(name, byApp)} ${verb} ${countLabel(days, "day")}`;
  if (!family) return total;
  const shown = versions
    .slice(0, 3)
    .map(([place, count], i) => `${shortModelName(names[place])} on ${i ? number(count) : countLabel(count, "day")}`);
  if (versions.length > 3) shown.push(`${versions.length - 3} more`);
  return total + "  ·  " + shown.join(", ");
}

export interface KeyItem {
  name: string;
  tone: SeriesTone;
  family: ModelFamily | null;
  logo: string | null;
  /** The entries with the highest amounts stay when the row runs out of width. */
  amount: number;
  value: string;
  share?: string;
  help: string;
}

const lookOf = ({ family, name, tone }: { family: ModelFamily | null; name: string; tone: SeriesTone }, byApp: boolean) => ({
  name: seriesName(name, byApp),
  tone,
  family,
  logo: byApp ? agentMarkUrl(name) : familyLogoUrl(family),
});

export function dayItems({ names, series }: DayChart, byApp: boolean, verb: string): KeyItem[] {
  return series.map((row) => ({
    ...lookOf(row, byApp),
    amount: row.days,
    value: countLabel(row.days, "day"),
    help: [
      tallySummary(row, names, byApp, verb),
      ...row.versions.slice(0, 12).map(([place]) => agentName(names[place])),
    ].join("\n"),
  }));
}

/** A bar has its true total even when overlapping groups add up to more. */
export function barParts({ series, totals }: UsageChart, bar: number): number[] {
  const parts = series.map((row) => row.parts[bar]);
  const sum = parts.reduce((all, part) => all + part, 0);
  return sum > 0 ? parts.map((part) => (part / sum) * totals[bar]) : parts;
}

export function barItems({ joined, reading, series }: UsageChart, metric: Metric, byApp: boolean, bar: number | null): KeyItem[] {
  const amounts = series.map(({ parts, total }) => (bar === null ? total : parts[bar]));
  const sum = amounts.reduce((all, amount) => all + amount, 0);
  return series.map((row, i) => {
    const ratio = sum > 0 ? amounts[i] / sum : 0;
    const share = ratio > 0 && ratio < 0.005 ? "<1%" : percent(ratio);
    const help = row.members.slice(0, 12).map(agentName);
    if (row.members.length > 12) help.push(`${row.members.length - 12} more`);
    if (reading === "share") {
      const unit = metric === "Sessions" ? "session" : "minute";
      help.push("", `One ${unit} can use several models, so this shows a proportion instead of a count.`);
    }
    if (bar === null ? row.joined : joined[bar].includes(i)) help.push("", SHARED_NOTE);
    return {
      ...lookOf(row, byApp),
      amount: row.total,
      value: reading === "share" ? share : METRICS[metric].text(amounts[i]),
      share: reading === "both" && ratio > 0 ? share : undefined,
      help: help.join("\n"),
    };
  });
}

export function tickText(value: number, metric: Metric): string {
  if (!value) return "0";
  return metric === "Active time" && value % 60 === 0 ? number(value / 60) + "h" : METRICS[metric].text(value);
}

export function selectOrder(order: HistoryOrder, column: HistoryOrder["column"]): HistoryOrder {
  return { column, ascending: column === order.column ? !order.ascending : column === "name" };
}

const byName = (a: Breakdown, b: Breakdown) =>
  Number(!a.name) - Number(!b.name) || a.name.localeCompare(b.name, "en", { numeric: true, sensitivity: "base" });

/** Missing measurements stay last in either direction. */
export function sortRows(rows: Breakdown[], { ascending, column }: HistoryOrder, byApp: boolean): Breakdown[] {
  const direction = ascending ? 1 : -1;
  if (column === "name") return [...rows].sort((a, b) => (a.name && b.name ? direction : 1) * byName(a, b));
  if (column === "Models used" && !byApp) {
    // One row is one model, so there is nothing to count.
    const place = ({ name }: Breakdown) => TONE_ORDER.indexOf(modelInfo(name).tone);
    return [...rows].sort((a, b) => place(a) - place(b) || byName(a, b));
  }
  const missing = ({ stats }: Breakdown) =>
    Number(column === "Bytes" ? stats.bytes === null : column === "Tokens" && stats.tokens === null);
  return [...rows].sort(
    (a, b) =>
      missing(a) - missing(b) ||
      direction * (quantity(a.stats, column) - quantity(b.stats, column)) ||
      byName(a, b),
  );
}

export const rowColor = (name: string, byApp: boolean) => toneColor(byApp ? agentTone(name) : modelInfo(name).tone);

/** The highest amounts of at most 18 equal parts of a range, which is as many bars as the figures have room for. */
export function sparkValues(values: number[]): number[] {
  const step = Math.max(1, Math.ceil(values.length / 18));
  return Array.from({ length: Math.ceil(values.length / step) }, (_, i) =>
    Math.max(...values.slice(i * step, (i + 1) * step)),
  );
}

export const measureOf = (metric: Metric) => (metric === "Bytes" ? "logged bytes" : metric.toLowerCase());
