import { useMemo, type ReactNode } from "react";
import { Segments } from "../../shared/components/Controls";
import { tipOf, useTip } from "../../shared/components/TipLayer";
import { axisCeiling, clockTime, compact, dollars, shortBytes, shortDollars } from "../../shared/format";
import { toneColor } from "../../shared/logos";
import { agentName } from "../../shared/rules";
import { useFitting, useSize } from "../../shared/size";
import { useApp } from "../../shared/state";
import type { OverviewBarChart, OverviewReport } from "../../shared/types";
import { useSelection } from "./selection";

const METRIC_LABELS = { Tokens: "Tokens", Cost: "Cost", "Request I/O": "Messages", "Data I/O": "Bytes" };
const GROUPINGS = [["Model", "Model"], ["App", "Agent"]] as const;
const METRICS = {
  Tokens: { key: "tokens", text: (value: number) => compact(Math.trunc(value)) },
  Cost: { key: "cost", text: dollars },
  "Request I/O": { key: "requests", text: (value: number) => compact(Math.trunc(value)) },
  "Data I/O": { key: "data", text: (value: number) => shortBytes(Math.trunc(value)) },
} as const;
type Metric = keyof typeof METRICS;

const sum = (values: number[]) => values.reduce((total, value) => total + value, 0);
/** What went to the models and what came from them, or the one amount of tokens or cost. */
const pair = (metric: Metric, values: number[]) => {
  const [up, down] = values.map(METRICS[metric].text);
  return down === undefined ? up : `↑ ${up}  ↓ ${down}`;
};

/** The last week by day and the last day by hour, with one set of controls and one legend. */
export function OverviewCharts({ charts, days, hours }: {
  charts: OverviewReport["usage"]["charts"];
  days: number[];
  hours: number[];
}) {
  const [{ grouping, metric }, select] = useSelection();
  const chart = (of: OverviewReport["usage"]["charts"]["days"]) =>
    of[grouping === "Model" ? "models" : "apps"][METRICS[metric].key];
  return (
    <section className="charts" aria-label={METRIC_LABELS[metric] + " by " + (grouping === "App" ? "agent" : "model")}>
      <div className="choices">
        <Segments
          label="Metric"
          items={(Object.keys(METRICS) as Metric[]).map((key) => [key, METRIC_LABELS[key]] as const)}
          value={metric}
          onChange={(metric) => select({ metric })}
        />
        <span className="hint">by</span>
        <Segments label="Color by" items={GROUPINGS} value={grouping} onChange={(grouping) => select({ grouping })} />
        <Legend chart={chart(charts.days)} metric={metric} />
      </div>
      <div className="pair">
        <Bars title="Last 7 days" chart={chart(charts.days)} metric={metric} starts={days.slice(0, -1)} />
        <div className="hairline vertical" />
        <Bars title="Last 24 hours" chart={chart(charts.hours)} metric={metric} starts={hours.slice(0, -1)} hourly />
      </div>
    </section>
  );
}

function chartTip(title: string, rows: [string, string][]) {
  return { ...tipOf(title, rows), compact: true };
}

// Names give way one at a time when the row is narrow.
function Legend({ chart, metric }: { chart: OverviewBarChart; metric: Metric }) {
  const tip = useTip();
  const ranked = chart.series
    .map(({ name, tone, values }) => ({ name: agentName(name), tone, amount: sum(values.map(sum)) }))
    .sort((a, b) => b.amount - a.amount);
  const [row, count] = useFitting<HTMLDivElement>(Math.min(5, ranked.length), ranked.map(({ name }) => name).join());
  const rest = ranked.slice(count);
  return (
    <div className="legend" ref={row}>
      {ranked.slice(0, count).map(({ name, tone }) => (
        <span key={name}>
          <i style={{ background: toneColor(tone) }} />
          {name}
        </span>
      ))}
      {rest.length > 0 && (
        <span
          {...tip(() =>
            chartTip(
              "Also in these charts",
              rest.map(({ name, amount }) => [name, METRICS[metric].text(amount)]),
            ),
          )}
        >
          +{rest.length}
        </span>
      )}
    </div>
  );
}

const LEFT = 50;
const ABOVE = 8;
const BELOW = 22;

/** Both sides share one scale. A side with little data keeps a sliver of room instead of a whole step. */
export function barPlan(width: number, height: number, { totals }: OverviewBarChart) {
  const mirrored = totals.length === 2;
  const [up, down] = [Math.max(...totals[0]), mirrored ? Math.max(...totals[1]) : 0];
  const step = axisCeiling(Math.max(up, down) / (mirrored ? 2 : 4));
  const top = Math.max(step, Math.ceil(up / step) * step);
  const bottom = !mirrored ? 0 : down < step * 0.4 ? step * 0.4 : Math.ceil(down / step) * step;
  const room = Math.max(1, height - ABOVE - BELOW);
  const slot = Math.max(1, (width - LEFT) / totals[0].length);
  const count = (limit: number) => Math.floor(limit / step + 0.001);
  return {
    step,
    scale: room / (top + bottom),
    zero: ABOVE + (room * top) / (top + bottom),
    slot,
    bar: Math.min(24, slot * 0.66),
    ticks: Array.from({ length: count(top) + count(bottom) + 1 }, (_, i) => (i - count(bottom)) * step),
  };
}

function Bars({ title, chart, metric, starts, hourly = false }: {
  title: string;
  chart: OverviewBarChart;
  metric: Metric;
  starts: number[];
  hourly?: boolean;
}) {
  const { openHistoryDay } = useApp();
  const tip = useTip();
  const [box, { width, height }] = useSize<HTMLDivElement>();
  const at = (values: number[][], slot: number) => values.map((side) => side[slot]);
  const dayOf = (slot: number) =>
    new Date(starts[slot]).toLocaleDateString("en-US", {
      weekday: "short",
      ...(hourly ? {} : { month: "short", day: "numeric" }),
    }) + (hourly ? " " + clockTime(starts[slot], false) : "");
  const content = (slot: number) =>
    chartTip(dayOf(slot), [
      ["Total", pair(metric, at(chart.totals, slot))],
      ...chart.series
        .map(({ name, values }) => ({ name, values: at(values, slot) }))
        .filter(({ values }) => values.some((value) => value > 0))
        .sort((a, b) => b.values[0] - a.values[0])
        .map(({ name, values }): [string, string] => [agentName(name), pair(metric, values)]),
    ]);
  const { slot } = barPlan(width, height, chart);
  return (
    <section className="cell">
      <div className="head">
        <span className="title">{title}</span>
        <span className="figure">{pair(metric, chart.totals.map(sum))}</span>
      </div>
      <div className="plot" ref={box} role="group" aria-label={title}>
        {width > 0 && (
          <>
            <BarDrawing {...{ width, height, chart, metric, starts, hourly }} />
            {starts.map((start, i) => (
              <button
                key={start}
                className="slot"
                style={{ left: LEFT + slot * i, width: slot }}
                aria-label={`Open ${dayOf(i)} in History`}
                onClick={() => openHistoryDay(start)}
                {...tip(() => content(i))}
              />
            ))}
          </>
        )}
      </div>
    </section>
  );
}

function BarDrawing({ width, height, chart, metric, starts, hourly }: {
  width: number;
  height: number;
  chart: OverviewBarChart;
  metric: Metric;
  starts: number[];
  hourly: boolean;
}) {
  const { step, scale, zero, slot, bar, ticks } = barPlan(width, height, chart);
  const last = starts.length - 1;
  const label = (i: number) => {
    if (i === last) return hourly ? "Now" : "Today";
    if (!hourly) return new Date(starts[i]).toLocaleDateString("en-US", { weekday: "short" });
    return i % 4 === 3 && i < last - 2 ? clockTime(starts[i], false).slice(0, 2) : "";
  };
  // The arrows sit beside zero, or at the edge when the steps are too close for that.
  const tight = step * scale < 40;
  const arrow = (sign: string, y: number): ReactNode => (
    <text className="arrow" x={tight ? 0 : LEFT - 7} y={y + 4} textAnchor={tight ? "start" : "end"}>
      {sign}
    </text>
  );
  const bars = useMemo(() => stacks(chart, scale, zero, slot, bar), [chart, scale, zero, slot, bar]);
  return (
    <svg aria-hidden="true">
      {ticks.map((value) => {
        const y = zero - value * scale;
        const amount = Math.abs(value);
        return (
          <g key={value}>
            <rect className="axis" x={LEFT} y={y} width={width - LEFT} height={value ? 0.7 : 1} />
            <text x={LEFT - 7} y={y + 4} textAnchor="end">
              {metric === "Cost" ? shortDollars(amount) : METRICS[metric].text(amount)}
            </text>
          </g>
        );
      })}
      {bars}
      {starts.map((start, i) => (
        <text
          key={start}
          x={hourly && i === last ? width : LEFT + slot * (i + 0.5)}
          y={height - 4}
          textAnchor={hourly && i === last ? "end" : "middle"}
        >
          {label(i)}
        </text>
      ))}
      {chart.totals.length === 2 && (
        <>
          {arrow("↑", tight ? ABOVE + 16 : zero - 18)}
          {arrow("↓", tight ? height - BELOW - 7 : zero + 18)}
        </>
      )}
    </svg>
  );
}

/** The share of a bar that a series gets. A bar is as high as its total, which counts a shared message once. */
function stacks({ series, totals }: OverviewBarChart, scale: number, zero: number, slot: number, bar: number) {
  return totals.flatMap((side, down) =>
    side.map((total, i) => {
      const all = sum(series.map(({ values }) => values[down][i]));
      const parts = series
        .map(({ name, tone, values }) => ({ name, tone, full: all ? (values[down][i] / all) * total * scale : 0 }))
        .filter(({ full }) => full > 0.4);
      const x = LEFT + slot * i + (slot - bar) / 2;
      const out = down ? 1 : -1;
      let base = zero;
      return parts.map(({ name, tone, full }, n) => {
        const outer = n === parts.length - 1;
        // A thin gap keeps two series apart without hiding the smallest ones.
        const size = Math.max(0.8, full - (!outer && full > 4 ? 1.5 : 0));
        const round = outer ? Math.min(4, size, bar / 2) : 0;
        const turn = down ? 0 : 1;
        const path = `M${x} ${base}v${out * (size - round)}a${round} ${round} 0 0 ${turn} ${round} ${out * round}h${bar - 2 * round}a${round} ${round} 0 0 ${turn} ${round} ${-out * round}v${-out * (size - round)}z`;
        base += out * full;
        return <path key={`${down}/${i}/${name}`} d={path} fill={toneColor(tone)} />;
      });
    }),
  );
}
