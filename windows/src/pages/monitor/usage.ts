import { compact, dollars, times } from "../../shared/format";
import { shortRange } from "../../shared/timeline";
import type { LiveLane, LiveReport, LiveUsageAmounts } from "../../shared/types";

export interface LiveUsage extends LiveUsageAmounts {
  priced: boolean;
  length: string;
}

export function usageOf({ now, start, usage }: LiveReport, priced: boolean): LiveUsage | null {
  const amounts = priced ? usage?.cost : usage?.tokens;
  if (!amounts) return null;
  const minutes = Math.floor((now - start) / 60_000);
  const length = minutes < 60 ? minutes + " min" : minutes % 60 ? shortRange(minutes) : minutes / 60 + " h";
  return { ...amounts, priced, length };
}

export const usageText = ({ priced }: LiveUsage, value: number) =>
  priced ? dollars(value) : compact(Math.trunc(value));

/** What a session has used since it started. */
export function usedBy({ timeline }: LiveLane, { priced }: Pick<LiveUsage, "priced">) {
  if (!timeline) return null;
  if (!priced) return timeline.tokens;
  return timeline.tokens && !timeline.usd ? null : timeline.usd;
}

/** The time that the total covers, and its comparison with the median for that duration. */
export function comparison(usage: LiveUsage): string {
  const { length, total, unpriced, usual } = usage;
  const covered = "in " + length;
  if (total <= 0) return unpriced ? "No list price for these models" : covered;
  if (!usual) return covered;
  const ratio = total / usual.total;
  if (ratio >= 1.5) return `${covered}, ${times(ratio)} median`;
  return covered + (ratio <= 0.6 ? ", median " + usageText(usage, usual.total) : ", near median");
}

/** The models that used the most, in the fixed order. */
export function leading({ models }: LiveUsage, count: number) {
  const most = [...models].sort((a, b) => b.total - a.total).slice(0, count);
  return models.filter((model) => most.includes(model));
}
