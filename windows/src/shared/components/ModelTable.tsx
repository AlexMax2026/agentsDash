import { useState, type CSSProperties, type ReactNode } from "react";
import { briefDay, compact, dollars, historyDate, number, percent, portion } from "../format";
import { Icon } from "../icons";
import { familyLogoUrl, toneColor } from "../logos";
import {
  cachedShare,
  COST_COLUMNS,
  COST_GROUPS,
  COST_NOTE,
  costOf,
  costShares,
  modelCosts,
  priceCoverage,
  selectColumn,
  sortModels,
  TOKEN_TYPES,
  unitemizedCosts,
  unitemizedTotals,
  type CostCells,
  type ModelColumn,
  type ModelOrder,
} from "../models";
import { periodTicks, type Periods } from "../periods";
import { modelInfo, shortModelName } from "../rules";
import type { ModelUsage, Unitemized } from "../types";
import { Segments } from "./Controls";
import { Blank } from "./Blank";
import { PeriodBars } from "./PeriodBars";
import { SeriesMark } from "./SeriesMark";
import { tipOf, useTip } from "./TipLayer";

const MARGIN = 19;
const CHECK = 16;
const COST = 56;

/** Widths of the columns. Null leaves a column out. */
export interface TableColumns {
  session: boolean;
  narrow: boolean;
  gap: number;
  name: number;
  seen: number | null;
  bars: number | null;
  tokens: number | null;
  cached: number | null;
  /** Where the costs begin, and the width of each cost column and of the space between two groups. */
  start: number;
  cell: number;
  space: number;
}

/** An open panel takes the room of the columns that it repeats. */
export function tableColumns(width: number, { open = false, session = false } = {}): TableColumns {
  const inner = width - 2 * MARGIN;
  const narrow = !session && inner < 755;
  let sizes: Omit<TableColumns, "session" | "narrow" | "start" | "cell">;
  if (session) {
    const narrow = width < 830;
    sizes = {
      gap: narrow ? 7 : 14, name: narrow ? 108 : 140, seen: null, bars: null, tokens: 50, cached: 52, space: narrow ? 8 : 23,
    };
  } else {
    const all = !open || inner >= 902;
    const stretch = (base: number, rate: number, max: number) =>
      Math.round(Math.min(max, base + Math.max(0, inner - 902) * rate));
    sizes = {
      gap: narrow ? 8 : stretch(12, .016, 28),
      name: stretch(118, .12, 185),
      seen: all ? 62 : null,
      bars: all ? stretch(84, .24, 280) : null,
      tokens: 50,
      cached: 52,
      space: narrow ? 0 : stretch(14, .04, 50),
    };
  }
  const { gap, name, seen, bars, tokens, cached, space } = sizes;
  const fixed = [session ? null : CHECK, name, seen, bars, tokens, COST, cached].filter((size) => size !== null);
  const start = MARGIN + fixed.reduce((sum, size) => sum + size + gap, 0);
  const cell = Math.max(1, (width - MARGIN - start - space * (COST_GROUPS.length - 1)) / COST_COLUMNS.length);
  return { session, narrow, ...sizes, start, cell };
}

/** What only the Model page has: a time axis, the usage of whole runs, and a choice that opens a panel. */
export interface TableChoice {
  periods: Periods;
  unitemized: Unitemized | null;
  picked: string[];
  showsUnitemized: boolean;
  show: (name: string) => void;
  toggle: (name: string) => void;
  clear: () => void;
  toggleUnitemized: () => void;
}

interface Line {
  label: string;
  color: string;
  logo: string | null;
  help: string;
  seen: number | null;
  seenHelp: string;
  bars: (number | null)[];
  tokens: number | null;
  cost: number | null;
  costHelp: string;
  cached: number | null;
  cachedHelp: string;
  cells: CostCells;
}

function modelLine(model: ModelUsage, unit: string): Line {
  const { name, stats, firstSeen, bars } = model;
  const { family, tone } = modelInfo(name);
  return {
    label: shortModelName(name),
    color: toneColor(tone),
    logo: familyLogoUrl(family),
    help: name || "Unknown",
    seen: firstSeen,
    seenHelp: firstSeen ? "First local record: " + historyDate(new Date(firstSeen)) : "Available after the index upgrade",
    bars,
    tokens: stats.tokens,
    cost: costOf(stats),
    costHelp: priceCoverage(stats, unit),
    cached: cachedShare(stats),
    cachedHelp: `${number(stats.cached)} of ${number(stats.input)} input tokens read from cache`,
    cells: modelCosts(model),
  };
}

function unitemizedLine(usage: Unitemized): Line {
  const { tokens, input, cached, coverage } = unitemizedTotals(usage);
  return {
    label: "Not itemized",
    color: "var(--secondary-ink)",
    logo: familyLogoUrl("Claude"),
    help: "Claude Code counted this in the totals of its runs and keeps no record of it. No other number on this page has it.",
    seen: usage.since,
    seenHelp: "Claude Code tells the total of a run since " + historyDate(new Date(usage.since)),
    bars: usage.bars,
    tokens,
    cost: usage.usd,
    costHelp: coverage,
    cached,
    cachedHelp: `${number(usage.tokens.read)} of ${number(input)} input tokens read from cache`,
    cells: unitemizedCosts(usage),
  };
}

const HELP: Record<ModelColumn, string> = {
  Model: "Sort by model family",
  "First seen": "First record of the model in your local logs, in any range, agent or project",
  Tokens: "Sort by input plus output tokens",
  Cost: COST_NOTE,
  Cached: "Share of input tokens read from cache",
};

export function ModelTable({ models, columns, order, onOrder, choice }: {
  models: ModelUsage[];
  columns: TableColumns;
  order: ModelOrder;
  onOrder: (order: ModelOrder) => void;
  choice?: TableChoice;
}) {
  const [spot, setSpot] = useState<number | null>(null);
  const unit = columns.session ? "model call" : "response";
  const rows = sortModels(models, order).map((model) => ({ name: model.name, line: modelLine(model, unit) }));
  const extra = choice?.unitemized ? unitemizedLine(choice.unitemized) : null;
  const lines = [...rows.map(({ line }) => line), ...(extra ? [extra] : [])];
  // One scale each for all rows, also for those outside of the scroll area.
  const highest = (values: (line: Line) => (number | null)[]) =>
    lines.reduce((peak, line) => values(line).reduce<number>((top, value) => Math.max(top, value ?? 0), peak), 0);
  const [tokenPeak, costPeak] = [highest(({ bars }) => bars), highest(({ cells }) => cells)];
  const total = costShares(models);
  const { gap, name, seen, bars, tokens, cached, start, narrow, space } = columns;
  const [group, setGroup] = useState(COST_GROUPS[0].name);
  const groups = narrow ? COST_GROUPS.filter(({ name }) => name === group) : COST_GROUPS;
  const first = narrow ? COST_GROUPS.slice(0, COST_GROUPS.indexOf(groups[0])).reduce((n, g) => n + g.columns.length, 0) : 0;
  const count = narrow ? groups[0].columns.length : COST_COLUMNS.length;
  const cell = narrow ? columns.cell * COST_COLUMNS.length / count : columns.cell;
  const stacked = !columns.session && !seen;
  const nameDate = (label: ReactNode, date: ReactNode) =>
    stacked ? <span className="name-date">{label}{date}</span> : <>{label}{seen && date}</>;

  const title = (column: ModelColumn, place: string) => {
    const sorted = order.column === column;
    return (
      <button
        className={sorted ? place + " aqua" : place}
        title={HELP[column]}
        aria-label={`${column}, ${sorted ? (order.ascending ? "sorted ascending" : "sorted descending") : "not sorted"}`}
        onClick={() => onOrder(selectColumn(order, column))}
      >
        {column}
        {sorted && <Icon name={order.ascending ? "arrow.up" : "arrow.down"} size={10} weight={2} />}
      </button>
    );
  };
  const values = (line: Line) => (
    <>
      {nameDate(
        <span className="model-name" title={line.help}>
          <SeriesMark logo={line.logo} color={line.color} />
          <span className="cut">{line.label}</span>
        </span>,
        <span className="seen" title={line.seenHelp}>{line.seen ? briefDay(line.seen) : "—"}</span>,
      )}
      {bars && <PeriodBars periods={choice!.periods} values={line.bars} peak={tokenPeak} name={line.label} color={line.color} />}
      {tokens && <span className="tokens" title={number(line.tokens) + " tokens"}>{compact(line.tokens)}</span>}
      <span className={line.cost == null ? "cost secondary" : "cost"} title={line.costHelp}>{dollars(line.cost)}</span>
      {cached && <span className="cached" title={line.cachedHelp}>{percent(line.cached, 1)}</span>}
      <CostRow line={line} peak={costPeak} usd={total.usd} whole={line === extra} cell={cell} first={first} count={count} onSpot={setSpot} />
    </>
  );

  const place = spot === null ? 0 : COST_COLUMNS.slice(0, spot + 1).filter(({ first }) => first).length - 1;
  const size = Object.fromEntries(
    Object.entries({ gap, name, seen, bars, tokens, cached, start, cell, space, cost: COST, check: CHECK }).map(
      ([key, value]) => [`--${key}`, `${value}px`],
    ),
  ) as CSSProperties;
  return (
    <div className={columns.session ? "model-table session" : "model-table"} style={size}>
      {spot !== null && spot >= first && spot < first + count && (
        <i className="spot" style={{ left: start + (spot - first) * cell + place * space }} />
      )}
      <div className="table-head">
        {choice && (
          <button
            className="check"
            title="Clear the selection"
            aria-label="Clear the selection"
            disabled={!choice.picked.length}
            onClick={choice.clear}
          >
            <i className="on"><Icon name="minus" size={12} weight={2.4} /></i>
          </button>
        )}
        <div className="values">
          {nameDate(title("Model", "model-name"), title("First seen", "seen"))}
          {bars && (
            <span
              className="axis"
              title="All rows share a square root scale. The busiest period in the table sets the maximum height."
            >
              {choice!.periods.title}
              <span className="ticks">
                {periodTicks(choice!.periods, bars).map(({ at, text }) => (
                  <span key={at} style={at === 1 ? { right: 0 } : { left: at * bars }}>{text}</span>
                ))}
              </span>
            </span>
          )}
          {tokens && title("Tokens", "tokens")}
          {title("Cost", "cost")}
          {cached && title("Cached", "cached")}
          <span className="cost-groups" title="Bar lengths use one square root scale for costs across the table.">
            {groups.map((group) => (
              <span key={group.name} style={{ gridTemplateColumns: `repeat(${group.columns.length}, var(--cell))` }}>
                {narrow ? (
                  <Segments label="Cost by" items={COST_GROUPS.map(({ name }) => name)} value={group.name} onChange={setGroup} />
                ) : <b>{group.name}</b>}
                {group.columns.map(([short]) => <span key={short}>{short}</span>)}
              </span>
            ))}
          </span>
        </div>
      </div>
      <div className="hairline" />
      <div className="rows">
        {rows.map(({ name: id, line }) => {
          if (!choice) return <div key={id} className="model-row values digits">{values(line)}</div>;
          const picked = choice.picked.includes(id);
          return (
            <div key={id} className={picked ? "model-row selected" : "model-row"}>
              <button className="check" aria-pressed={picked} aria-label={"Select " + line.label} onClick={() => choice.toggle(id)}>
                <i className={picked ? "on" : ""}>{picked && <Icon name="checkmark" size={12} weight={2.4} />}</i>
              </button>
              <button className="values digits" aria-pressed={picked} onClick={() => choice.show(id)}>{values(line)}</button>
            </div>
          );
        })}
        {!rows.length && (
          <Blank icon="cpu" title="No matching models" reason="Try another period or adjust the filters." />
        )}
      </div>
      <div className="hairline" />
      <div className="shares digits">
        <span className="hint">% of cost</span>
        <span className="costs">
          {total.usd > 0 &&
            COST_COLUMNS.slice(first, first + count).map(({ title: column, first: startsGroup }, i) => (
              <b key={column} className={startsGroup ? "first" : ""} title={`${column} · ${dollars(total.columns[first + i])}`}>
                {portion(total.columns[first + i] / total.usd).replace("%", "")}
              </b>
            ))}
        </span>
      </div>
      {/* Below the shares, because none of them has it. */}
      {extra && (
        <div className={choice!.showsUnitemized ? "model-row extra selected" : "model-row extra"}>
          <button className="values digits" aria-pressed={choice!.showsUnitemized} onClick={choice!.toggleUnitemized}>
            {values(extra)}
          </button>
        </div>
      )}
    </div>
  );
}

/** Each known cost has a track. An empty one is zero, and none means that nobody tells. */
function CostRow({ line: { label, color, cells }, peak, usd, whole, cell, first, count, onSpot }: {
  line: Line;
  peak: number;
  usd: number;
  /** Of whole runs, which name no agent or effort. */
  whole: boolean;
  cell: number;
  first: number;
  count: number;
  onSpot: (column: number | null) => void;
}) {
  const tip = useTip();
  // The token types share the whole cost of a row.
  const own = cells.slice(-TOKEN_TYPES).reduce<number>((sum, value) => sum + (value ?? 0), 0);
  const content = (column: number): ReturnType<typeof tipOf> => {
    const title = `${label} · ${COST_COLUMNS[column].title}`;
    const value = cells[column];
    if (value == null) {
      return whole && own ? tipOf(title, [], "Claude Code only gives a total for each run") : tipOf(title, [["Cost", "Unpriced"]]);
    }
    const share = own ? portion(value / own) : "—";
    return tipOf(title, [
      ["Cost", dollars(value)],
      [whole ? "Of this" : "Of " + label, share],
      ...(whole ? [] : [["Of all", usd ? portion(value / usd) : "—"] as [string, string]]),
    ]);
  };
  const cost = (column: number): ReactNode => {
    const value = cells[column];
    const { onMouseMove, onMouseLeave } = tip(() => content(column));
    return (
      <span
        key={column}
        className={COST_COLUMNS[column].first ? "first" : ""}
        data-cell={column}
        aria-label={`${COST_COLUMNS[column].title} ${value == null ? "unknown" : dollars(value)}`}
        onMouseEnter={() => onSpot(column)}
        onMouseMove={onMouseMove}
        onMouseLeave={() => {
          onSpot(null);
          onMouseLeave();
        }}
      >
        {value != null && (
          <span className="track">
            {value > 0 && <i style={{ width: `${100 * Math.sqrt(value / peak)}%`, background: color }} />}
          </span>
        )}
      </span>
    );
  };
  return (
    <span className="costs">
      {COST_COLUMNS.slice(first, first + count).map((_, column) => cost(first + column))}
      {whole && first < COST_COLUMNS.length - TOKEN_TYPES && (
        <span className="unknown" style={count < COST_COLUMNS.length ? { width: "100%" } : undefined}>
          {count < COST_COLUMNS.length ? "Unknown" : cell >= 36 ? "Claude Code does not say which agent or effort" : "Agent and effort unknown"}
        </span>
      )}
    </span>
  );
}
