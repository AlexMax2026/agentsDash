import { calendarWeekEdges, compact, dateSpan, daysSinceMonday, shortDay } from "./format";

const DAY = 86_400_000;

/** The bars of a range: one per interval up to a month, then one per week, and one per four weeks after 14 months. */
export interface Periods {
  /** Intervals in a bar. A calendar week can be cut at either end. */
  step: 1 | 7 | 28;
  hourly: boolean;
  bars: [start: number, end: number][];
  title: string;
}

export function periodsOf(edges: number[]): Periods {
  const count = edges.length - 1;
  const step = count <= 31 ? 1 : count <= 420 ? 7 : 28;
  const cuts = step === 7 ? calendarWeekEdges(edges) : edges.filter((_, i) => i % step === 0 || i === count);
  const bars = cuts.slice(1).map((end, i): [number, number] => [cuts[i], end]);
  // The shortest day has 23 hours.
  const hourly = bars.length > 0 && bars[0][1] - bars[0][0] < 23 * 3_600_000;
  return { step, hourly, bars, title: (hourly ? "Hourly" : { 1: "Daily", 7: "Weekly", 28: "4-week" }[step]) + " tokens" };
}

const hour = (time: Date) => String(time.getHours()).padStart(2, "0") + ":00";

export function periodLabel({ step, hourly, bars }: Periods, index: number): string {
  const [start, end] = bars[index];
  const [first, last] = [new Date(start), new Date(end - 1)];
  if (hourly) return first.toLocaleDateString("en-US", { weekday: "short" }) + " " + hour(first);
  if (step === 1) return first.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" });
  return step === 7 ? `${shortDay(first)} – ${shortDay(last)}` : dateSpan(start, end - 1);
}

export function highestPeriod(periods: Periods, values: (number | null)[]): string {
  const top = Math.max(0, ...values.map((value) => value ?? 0));
  return top ? `Most: ${periodLabel(periods, values.indexOf(top))}, ${compact(top)}` : "No usage";
}

/**
 * Labels below the bars, at a fraction of the width. A short range names both ends. A longer one names its months, or
 * fewer of them until each label has room.
 */
export function periodTicks({ step, hourly, bars }: Periods, width: number, room = 30): { at: number; text: string }[] {
  if (!bars.length) return [];
  const [first, last] = [bars[0][0], bars[bars.length - 1][1]];
  const start = new Date(first);
  if (step === 1) {
    return [
      { at: 0, text: hourly ? hour(start) : shortDay(start) },
      { at: 1, text: hourly ? "Now" : "Today" },
    ];
  }
  const origin = step === 7 ? first - daysSinceMonday(start) * DAY : first;
  const length = bars.length * step * DAY;
  const months: Date[] = [];
  for (let month = start; month.getTime() < last; month = new Date(month.getFullYear(), month.getMonth() + 1, 1)) {
    if (month !== start || start.getDate() === 1) months.push(month);
  }
  const space = (width * 28 * DAY) / length;
  const every = [1, 2, 3, 4, 6, 12].find((count) => count * space >= room) ?? 24;
  return months.flatMap((month) => {
    const at = (month.getTime() - origin) / length;
    if ((month.getFullYear() * 12 + month.getMonth()) % every || at * width + room > width) return [];
    const year = month.getMonth() === 0 && months.length > 12;
    return [{ at, text: month.toLocaleDateString("en-US", year ? { year: "numeric" } : { month: "short" }) }];
  });
}
