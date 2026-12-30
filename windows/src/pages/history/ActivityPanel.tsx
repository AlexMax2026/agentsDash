import { memo, useMemo, useState } from "react";
import { Segments } from "../../shared/components/Controls";
import { GroupName } from "../../shared/components/SeriesMark";
import { countLabel, daysSinceMonday, fullDay, number, percent } from "../../shared/format";
import { useHeat } from "../../shared/heat";
import { agentName, shortModelName } from "../../shared/rules";
import { useApp } from "../../shared/state";
import type { DayChart, DayChartSeries, RangeCharts, SeriesTone } from "../../shared/types";
import {
  dayItems,
  familySummary,
  leadersOf,
  leads,
  METRICS,
  monthLabels,
  overlap,
  rangeDate,
  spans,
  tallySummary,
  type Leaders,
  type Metric,
  type Span,
} from "./calendar";
import {
  boxOf,
  boxPath,
  ColorKey,
  FittingText,
  HeatScale,
  PlotFooter,
  radiusOf,
  WeekGrid,
  type Cell,
} from "./plot";
import { UsageBars } from "./UsageBars";

export interface Activity {
  title: string;
  /** What is counted, in a sentence. */
  measure: string;
  metric: Metric;
  charts: RangeCharts;
  /** The bounds of the days. */
  edges: number[];
  values: number[];
  read: (day: number) => [amount: string, count: string];
  /** What the range adds up to, from the longest to the shortest text. */
  totals: string[];
  totalsHelp?: string;
}

export interface ViewProps {
  activity: Activity;
  byApp: boolean;
  /** Whether the range has more than one year. */
  long: boolean;
  selection: Span | null;
  onPick: (start: number, scope: "Day" | "Week") => void;
}

export function ActivityPanel({ activity, selection, onPick }: Pick<ViewProps, "activity" | "selection" | "onPick">) {
  const { updateView, view: { historyGroup, historyPeriod, historyRange } } = useApp();
  const { charts, measure, metric, title } = activity;
  const byApp = historyGroup === "App";
  const daily = historyPeriod === "Daily";
  const hint = !daily
    ? `Each bar is split by ${byApp ? "agent" : "the company behind each model"}.`
    : metric === "Models used" && !byApp
      ? "Each distinct model adds one band in its family color."
      : `Colors show the ${byApp ? "agent" : "model"} with the highest ${measure} each day. Joint leaders share the day.`;
  const { cumulative, days, weekly } = charts[byApp ? "apps" : "models"][METRICS[metric].chart];
  const props = { activity, byApp, long: ["2yr", "5yr"].includes(historyRange), selection, onPick };
  return (
    <section className="activity">
      <div className="line head">
        <b>{title}</b>
        <span className="spacer" />
        <span className="hint">Color by</span>
        <span title={hint}>
          <Segments
            label="Color by"
            items={[["App", "Agent"], "Model"]}
            value={historyGroup}
            onChange={(historyGroup) => updateView({ historyGroup })}
          />
        </span>
        <Segments
          label="Period"
          items={["Daily", "Weekly", "Cumulative"]}
          value={historyPeriod}
          onChange={(historyPeriod) => updateView({ historyPeriod })}
        />
      </div>
      {daily ? (
        <Days {...props} chart={days} />
      ) : (
        <UsageBars
          key={historyPeriod}
          {...props}
          chart={historyPeriod === "Weekly" ? weekly : cumulative}
          cumulative={historyPeriod === "Cumulative"}
        />
      )}
    </section>
  );
}

const cellOf = (place: number): Cell => ({ column: Math.floor(place / 7), row: place % 7 });

function Days({ activity, byApp, chart, long, selection, onPick }: ViewProps & { chart: DayChart }) {
  const { charts, edges, measure, metric, read, totals, totalsHelp, values } = activity;
  const [over, setOver] = useState<number | null>(null);
  const [focus, setFocus] = useState<number | null>(null);
  const days = useMemo(() => spans(edges), [edges]);
  const lead = daysSinceMonday(new Date(edges[0]));
  const labels = useMemo(() => monthLabels(days, lead, 7), [days, lead]);
  const leaders = useMemo(() => leadersOf(chart), [chart]);
  const distinct = metric === "Models used" && !byApp;
  const verb = distinct ? "used on" : "led";
  const items = dayItems(chart, byApp, verb);
  const dayAt = ({ column, row }: Cell) => {
    const day = column * 7 + row - lead;
    return day >= 0 && day < days.length ? day : null;
  };

  const hover = over !== null && over < days.length ? over : null;
  const focused = focus === null ? null : (chart.series[focus] ?? null);
  const members = hover === null ? null : leaders[hover];
  // A day with several models has no single hue.
  const tone = hover === null ? focused?.tone : distinct && members?.tones[1] ? null : members?.tones[0];
  const peak = values.indexOf(Math.max(...values));
  return (
    <>
      <WeekGrid
        name="Daily activity. Select a day or use the controls below."
        columns={Math.ceil((days.length + lead) / 7)}
        labels={labels}
        ringed={days.flatMap((day, i) => (i === hover || overlap(selection, day) ? [cellOf(i + lead)] : []))}
        onPoint={(cell) => setOver(cell && dayAt(cell))}
        onPick={(cell) => {
          const day = dayAt(cell);
          if (day !== null) onPick(edges[day], "Day");
        }}
      >
        {(step, rowHeight) => <DayCells step={step} rowHeight={rowHeight} lead={lead} chart={chart} leaders={leaders} focused={focused} />}
      </WeekGrid>
      <PlotFooter
        facts={
          <>
            <FittingText texts={totals} help={totalsHelp} />
            <span className="line secondary">
              <span>{countLabel(charts.active, "active day")}</span>
              <span>·</span>
              <span title="The most days in a row with activity">{number(charts.streak)}-day streak</span>
              {values[peak] > 0 && (
                <>
                  <span>·</span>
                  <button className="aqua" onClick={() => onPick(edges[peak], "Day")}>
                    {`Peak ${rangeDate(edges[peak], long)}  ↗`}
                  </button>
                </>
              )}
            </span>
          </>
        }
        reading={
          hover !== null ? (
            <DayReading
              date={
                long
                  ? fullDay(new Date(edges[hover]))
                  : new Date(edges[hover]).toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" })
              }
              reading={read(hover)}
              leaders={members}
              total={values[hover]}
              metric={metric}
              byApp={byApp}
            />
          ) : (
            focused && <span className="cut">{tallySummary(focused, chart.names, byApp, verb)}</span>
          )
        }
      >
        {items.length ? (
          <ColorKey
            items={items}
            lit={(i) => hover !== null && leads(chart.series[i], chart.leaders[hover])}
            focus={focus}
            onFocus={setFocus}
          >
            <HeatScale
              tone={tone ?? "neutral"}
              level={hover === null ? null : chart.levels[hover]}
              top={METRICS[metric].text(chart.top) + "+"}
              help="Shade shows the day's total across all groups, capped at the 95th percentile of nonzero days."
            />
          </ColorKey>
        ) : (
          <div className="plot-key hint">No measured {measure}</div>
        )}
      </PlotFooter>
    </>
  );
}

const NOBODY: { tones: SeriesTone[]; amount: number } = { tones: ["neutral"], amount: 0 };

const DayCells = memo(function DayCells({ step, rowHeight, lead, chart, leaders, focused }: {
  step: number;
  rowHeight: number;
  /** Days of the first week before the range. */
  lead: number;
  chart: DayChart;
  leaders: (Leaders | null)[];
  focused: DayChartSeries | null;
}) {
  const heat = useHeat();
  const radius = radiusOf(step);
  return chart.levels.map((level, day) => {
    const box = boxOf(step, rowHeight, cellOf(day + lead));
    const { amount, tones } = leaders[day] ?? NOBODY;
    const count = tones.length;
    const slot = box.height / count;
    // Each shape reaches from its place to the end, below the next one. So no seam shows between two of them.
    const shape = (i: number) =>
      amount === null
        ? boxPath({ ...box, height: slot * (count - i) }, i ? [radius, radius, 0, 0] : [radius, radius, radius, radius])
        : boxPath(
            { ...box, x: box.x + (box.width * i) / count, width: (box.width * (count - i)) / count },
            i ? [0, radius, radius, 0] : [radius, radius, radius, radius],
          );
    return (
      <g key={day} opacity={focused && !leads(focused, chart.leaders[day]) ? 0.16 : undefined}>
        {tones.map((tone, i) => <path key={i} d={shape(i)} fill={heat(tone, level)} />)}
        {amount === null &&
          slot >= 4 &&
          tones.map((tone, i) =>
            i > 0 && tone === tones[i - 1] ? (
              <rect
                key={i}
                x={box.x}
                y={box.y + slot * (count - i) - 0.5}
                width={box.width}
                height={0.5}
                fill="var(--pane)"
              />
            ) : null,
          )}
      </g>
    );
  });
});

function DayReading({ date, reading: [amount, count], leaders, total, metric, byApp }: {
  date: string;
  reading: [string, string];
  leaders: Leaders | null;
  total: number;
  metric: Metric;
  byApp: boolean;
}) {
  return (
    <>
      <span className="secondary">{date}</span>
      <b>{amount}</b>
      <span className="secondary">{leaders ? "·" : "·   " + count}</span>
      {leaders &&
        (leaders.names.length === 1 ? (
          <GroupName name={leaders.names[0]} byApp={byApp} />
        ) : (
          <span className="cut">
            {leaders.amount === null
              ? familySummary(leaders.names)
              : leaders.names.map(byApp ? agentName : shortModelName).join(", ")}
          </span>
        ))}
      {leaders && leaders.amount !== null && (
        <>
          <span>{METRICS[metric].text(leaders.amount) + (leaders.names.length > 1 ? " each" : "")}</span>
          {["Bytes", "Tokens"].includes(metric) && total > 0 && (
            <span className="secondary">{percent(leaders.amount / total, 1)}</span>
          )}
        </>
      )}
    </>
  );
}
