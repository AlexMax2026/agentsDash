import { compact, countLabel } from "./format";
import { TONE_ORDER } from "./logos";
import { agentName, modelInfo } from "./rules";
import type { ModelUsage, Stats, Unitemized } from "./types";

export const COST_NOTE =
  "Standard API rates in USD, or the prices you set. Estimates exclude subscriptions and discounts.";

export const SHARED_NOTE = "One message can count for several models. Totals count it once.";

const average = (sum: number | null | undefined, count: number) => (sum != null && count > 0 ? sum / count : null);

export const costOf = ({ estimate }: Stats) => (estimate ? estimate.input + estimate.output : null);
export const costPerResponse = (stats: Stats) => average(costOf(stats), stats.estimate?.priced ?? 0);
export const tokensPerResponse = ({ tokens, responses, missing }: Stats) => average(tokens, responses - missing);
export const outputPerResponse = ({ output, responses, missing }: Stats) => average(output, responses - missing);
export const cachedShare = ({ cached, input }: Pick<Stats, "cached" | "input">) => average(cached, input ?? 0);
export const newInput = ({ input, cached, written }: Stats) =>
  input == null ? null : Math.max(0, input - (cached ?? 0) - (written ?? 0));
export const outputPerMinute = ({ speed }: Stats) => (speed == null ? null : speed * 60);

export const tokenRate = (perMinute: number) => compact(Math.round(perMinute)) + " tok/min";
export const logsOf = ({ apps }: ModelUsage) => new Intl.ListFormat("en-US").format(apps.map(agentName)) + " logs";

/** `unit` is what the page calls a response. */
export function priceCoverage(stats: Stats, unit: string): string {
  if (!stats.estimate?.priced) return "No price for this model. Select it on the Model page and choose Set price.";
  const open = stats.responses - stats.estimate.priced;
  return open > 0 ? `${COST_NOTE} ${countLabel(open, unit)} without a price or token details.` : COST_NOTE;
}

/** What Claude Code counted in its runs and lists in no response. */
export function unitemizedTotals({ tokens: { read, write, output, new: fresh }, usd, itemized, models }: Unitemized) {
  const input = read + write + fresh;
  const open = models.reduce((sum, model) => sum + (model.usd == null ? model.tokens : 0), 0);
  return {
    input,
    tokens: input + output,
    cached: average(read, input),
    /** Of everything that Claude Code cost. */
    share: usd ? usd / (usd + itemized) : null,
    coverage:
      usd == null
        ? "No price for these models."
        : open > 0
          ? `${COST_NOTE} Left out: ${compact(open)} tokens of models without a price.`
          : COST_NOTE,
  };
}

/** The cost table. A model tells its dollars in the order of these columns. */
export const COST_GROUPS = [
  { name: "Agent", columns: [["Main", "Main sessions"], ["Sub", "Subagents"]] },
  {
    name: "Effort",
    columns: [
      ["low", "low effort"],
      ["med", "medium effort"],
      ["high", "high effort"],
      ["xhigh", "xhigh effort"],
      ["max", "max effort"],
    ],
  },
  {
    name: "Token type",
    columns: [["Read", "Cache reads"], ["Write", "Cache writes"], ["Out", "Output"], ["New", "New input"]],
  },
];
export const COST_COLUMNS = COST_GROUPS.flatMap(({ columns }) =>
  columns.map(([name, title], i) => ({ name, title, first: i === 0 })),
);
export const TOKEN_TYPES = 4;

/** Dollars per column. Null where nobody tells: without a price, and for the agent and effort of a whole run. */
export type CostCells = (number | null)[];

export function modelCosts({ matrix: { agents, efforts, tokens }, stats }: ModelUsage): CostCells {
  return stats.estimate ? [...agents, ...efforts, ...tokens] : COST_COLUMNS.map(() => null);
}

export function unitemizedCosts({ cost, usd }: Unitemized): CostCells {
  const types = usd == null ? [null, null, null, null] : [cost.read, cost.write, cost.output, cost.new];
  return [...COST_COLUMNS.slice(TOKEN_TYPES).map(() => null), ...types];
}

/** Main sessions and subagents share the whole cost. */
export function costShares(models: ModelUsage[]): { usd: number; columns: number[] } {
  const rows = models.map(modelCosts);
  const columns = COST_COLUMNS.map((_, i) => rows.reduce((sum, row) => sum + (row[i] ?? 0), 0));
  return { usd: columns[0] + columns[1], columns };
}

export type ModelColumn = "Model" | "First seen" | "Tokens" | "Cost" | "Cached";
export interface ModelOrder {
  column: ModelColumn;
  ascending: boolean;
}

export function selectColumn(order: ModelOrder, column: ModelColumn): ModelOrder {
  return { column, ascending: column === order.column ? !order.ascending : column === "Model" };
}

/** Ties keep the order of the families. What has no value comes last in either direction. */
export function sortModels(models: ModelUsage[], { column, ascending }: ModelOrder): ModelUsage[] {
  const place = ({ name }: ModelUsage) => TONE_ORDER.indexOf(modelInfo(name).tone);
  const family = [...models].sort(
    (a, b) => place(a) - place(b) || a.name.localeCompare(b.name, "en-US", { numeric: true }),
  );
  if (column === "Model") return ascending ? family : family.reverse();
  const value = (model: ModelUsage) =>
    ({
      "First seen": model.firstSeen,
      Tokens: model.stats.tokens,
      Cost: costOf(model.stats),
      Cached: cachedShare(model.stats),
    })[column];
  return family.sort((a, b) => {
    const [x, y] = [value(a), value(b)];
    if (x == null || y == null) return Number(x == null) - Number(y == null);
    return ascending ? x - y : y - x;
  });
}
