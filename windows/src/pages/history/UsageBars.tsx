import { memo, useId, useMemo, useState } from "react";
import { countLabel } from "../../shared/format";
import { toneColor } from "../../shared/logos";
import { textWidth, useSize } from "../../shared/size";
import type { UsageChart, UsageMilestone } from "../../shared/types";
import type { ViewProps } from "./ActivityPanel";
import { barItems, barParts, METRICS, monthLabels, overlap, rangeDate, spans, tickText } from "./calendar";
import { Axis, boxPath, ColorKey, FittingText, gapOf, PlotFooter, Ring } from "./plot";

export function UsageBars({ activity, byApp, chart, cumulative, long, selection, onPick }: ViewProps & {
  chart: UsageChart;
  cumulative: boolean;
}) {
  const { charts, measure, metric, totals: texts, totalsHelp } = activity;
  const { milestones, totals } = chart;
  const weeks = useMemo(() => spans(charts.weeks), [charts.weeks]);
  const labels = useMemo(() => monthLabels(weeks), [weeks]);
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const baseline = height - 1;
  const [over, setOver] = useState<number | null>(null);
  const [focus, setFocus] = useState<number | null>(null);
  const hover = over !== null && over < weeks.length ? over : null;
  const items = barItems(chart, metric, byApp, hover);
  const text = METRICS[metric].text;
  const date = (ms: number) => rangeDate(ms, long);

  const top = Math.max(...totals);
  const peak = totals.indexOf(top);
  // The tallest bar clears the axis, and so does the date above the highest milestone.
  const unit = Math.min((baseline - 8) / Math.max(1, top), ...milestones.slice(-1).map(({ value }) => (baseline - 18) / value));
  const step = width / weeks.length;
  const outline = (bar: number) => {
    const height = Math.max(1, totals[bar] * unit);
    const wide = step - gapOf(step);
    const radius = Math.min(3, wide / 3, height);
    return boxPath({ x: bar * step + gapOf(step) / 2, y: baseline - height, width: wide, height }, [radius, radius, 0, 0]);
  };
  const outlines = totals.map((total, bar) => (total > 0 && width ? outline(bar) : ""));

  const reading = (bar: number, gain: boolean) => {
    const [first, end] = weeks[bar];
    const added = totals[bar] - (bar ? totals[bar - 1] : 0);
    return (
      <span className="line wide">
        <span className="secondary">{cumulative ? "Through " + date(end - 1) : `${date(first)} – ${date(end - 1)}`}</span>
        <b>{text(totals[bar])}</b>
        {gain && (
          // Sessions and models count once, in the week they first appear.
          <span className="secondary">
            +{text(added)}{["Sessions", "Models used"].includes(metric) && " new"} that week
          </span>
        )}
      </span>
    );
  };
  return (
    <>
      <div
        className="plot"
        ref={ref}
        title={(cumulative ? "Lines mark the day the total reached each step. " : "") + "Select a bar for that week."}
      >
        <Axis labels={labels} step={step} width={width} />
        <svg
          role="img"
          aria-label={[
            `${cumulative ? "Cumulative" : "Weekly"} ${metric.toLowerCase()}`,
            ...milestones.map(({ time, value }) => `${tickText(value, metric)} on ${date(time)}`),
          ].join(", ")}
          height={height}
          onMouseMove={({ clientX, currentTarget }) => {
            const bar = Math.floor((clientX - currentTarget.getBoundingClientRect().left) / step);
            setOver(bar >= 0 && bar < weeks.length ? bar : null);
          }}
          onMouseLeave={() => setOver(null)}
          onClick={() => hover !== null && onPick(weeks[hover][0], "Week")}
        >
          <rect width="100%" height="100%" fill="transparent" />
          <rect y={baseline} width="100%" height={1} fill="var(--line)" />
          {[0, ...(cumulative ? milestones.map(({ value }) => value) : top > 0 ? [top] : [])].map((value) => (
            <text key={value} className="tick" x={-4} y={Math.min(height - 3, baseline - value * unit + 4)}>
              {tickText(value, metric)}
            </text>
          ))}
          {width > 0 && (
            <>
              <Bars baseline={baseline} chart={chart} outlines={outlines.join("")} step={step} unit={unit} focus={focus} />
              <Ring
                path={outlines.filter((_, bar) => bar === hover || overlap(selection, weeks[bar])).join("")}
                step={step}
              />
              {milestones.map((mark, i) => (
                <Milestone
                  key={mark.value}
                  mark={mark}
                  first={!i}
                  x={mark.bar * step}
                  y={baseline - mark.value * unit}
                  date={date(mark.time)}
                />
              ))}
            </>
          )}
        </svg>
      </div>
      <PlotFooter
        facts={
          <>
            <FittingText texts={texts} help={totalsHelp} />
            {cumulative
              ? reading(totals.length - 1, false)
              : top > 0 && (
                  <button className="aqua" onClick={() => onPick(weeks[peak][0], "Week")}>
                    {`Peak week  ·  ${date(weeks[peak][0])}  ↗`}
                  </button>
                )}
          </>
        }
        reading={hover !== null && reading(hover, cumulative)}
      >
        {items.length ? (
          <ColorKey items={items} values focus={focus} onFocus={setFocus} />
        ) : (
          <div className="plot-key hint">No measured {measure}</div>
        )}
      </PlotFooter>
    </>
  );
}

const Bars = memo(function Bars({ baseline, chart, outlines, step, unit, focus }: {
  baseline: number;
  chart: UsageChart;
  /** The shapes of all bars, which cut the parts. */
  outlines: string;
  step: number;
  unit: number;
  focus: number | null;
}) {
  const id = useId();
  const wide = step - gapOf(step);
  return (
    <>
      <clipPath id={id}>
        <path d={outlines} />
      </clipPath>
      <g clipPath={`url(#${id})`} shapeRendering="crispEdges">
        {chart.totals.map((total, bar) => {
          if (total <= 0) return null;
          const x = bar * step + gapOf(step) / 2;
          // An amount too small to see still has a line.
          const scale = Math.max(1, total * unit) / total;
          let base = baseline;
          return barParts(chart, bar).map((part, i) => {
            const height = part * scale;
            if (height <= 0) return null;
            const above = base < baseline;
            base -= height;
            return (
              <g key={`${bar} ${i}`}>
                <rect
                  x={x}
                  y={base}
                  width={wide}
                  height={height}
                  fill={toneColor(chart.series[i].tone)}
                  opacity={focus === null || focus === i ? undefined : 0.16}
                />
                {above && height >= 3 && <rect x={x} y={base + height - 1} width={wide} height={1} fill="var(--pane)" />}
              </g>
            );
          });
        })}
      </g>
    </>
  );
});

/** The line stops at the first bar that reaches the step. Its texts give way when the line is short. */
function Milestone({ mark, first, x, y, date }: { mark: UsageMilestone; first: boolean; x: number; y: number; date: string }) {
  const days = countLabel(mark.days, "day");
  const pace = first ? days : mark.days ? "+" + days : "same day";
  const room = x - 9 - textWidth(date, 11, 500);
  return (
    <>
      <rect y={y - 0.5} width={x} height={1} fill="var(--line)" />
      {room >= 0 && (
        <text className="milestone" x={x - 9} y={y - 6}>
          <tspan className="when">{date}</tspan>
          {room >= textWidth(pace, 11) + 6 && <tspan dx={6}>{pace}</tspan>}
        </text>
      )}
      <circle cx={x} cy={y} r={4} fill="var(--primary-ink)" stroke="var(--pane)" strokeWidth={1.5} />
    </>
  );
}
