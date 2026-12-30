// How usage changed over time — parity with the chart in mac/Shared/Reports/Charts.swift.
// A session overlays input cache hits on token rates. A day shows its hours as bars, stacked for amounts and side by side for
// counts that can overlap.
import { useRef, useState } from "react";
import { clockTime, compact, minutes, percent, quantity, shortBytes, shortDay } from "../format";
import { cachedShare } from "../models";
import { useSize } from "../size";
import { logScale, trendCeiling, trendHeight, trendTick } from "../trend";
import type { Point, Stats } from "../types";
import { Blank } from "./Blank";

export interface TrendSeries {
  name: string;
  color: string;
  values: number[];
}

interface TrendProps {
  points: Point[];
  total: Stats;
  series: TrendSeries[];
  metric: string;
  logarithmic?: boolean;
  /** Opens the hour under the pointer. With it the chart shows one day. */
  onDrill?: (point: Point) => void;
}

const DAY = 86_400_000;
const LEFT = 65;
// History reserves space for a persistent reading. Session readings appear on hover.
const plotTop = (day: boolean) => day ? 32 : 8;
const isBytes = (metric: string) => ["Bytes", "Sent", "Received"].includes(metric);
const clamp = (value: number, least: number, most: number) => Math.max(least, Math.min(most, value));

/** The parent sizes it. It needs a new key for another metric, since its axis only grows while it is open. */
export function Trend(props: TrendProps) {
  const [root, { width, height }] = useSize<HTMLDivElement>();
  const { metric, points, total } = props;
  const missing = isBytes(metric) ? total.bytes == null : metric === "Tokens" && total.tokens == null;
  return (
    <div className="trend-plot" ref={root}>
      {!points.length || !total.events ? (
        <Blank icon="waveform.path.ecg" title="No activity in this range" reason="Choose a wider range or clear a filter." />
      ) : missing ? (
        <Blank
          icon="waveform.path.ecg"
          title="No measurement reported"
          reason="The matched events contain no values for this metric."
        />
      ) : (
        width > 0 && <Plot {...props} width={Math.max(10, width - (props.onDrill ? 68 : 107))} height={Math.max(10, height - plotTop(!!props.onDrill) - 22)} />
      )}
    </div>
  );
}

function Plot({ points, series, metric, logarithmic, onDrill, width, height }: TrendProps & {
  width: number;
  height: number;
}) {
  const held = useRef(0);
  /** Where the pointer is, as a share of the width. */
  const [pointer, setPointer] = useState<number | null>(null);

  const day = onDrill !== undefined;
  const bytes = isBytes(metric);
  const grouped = day && ["Sessions", "Active time"].includes(metric);
  const count = points.length;
  const start = points[0].start;
  const span = Math.max(1, points[count - 1].start - start);
  const places = points.map((_, i) => width * (i + 0.5) / count);
  const hits = day ? [] : points.map(({ stats }) => cachedShare(stats));
  const floor = Math.min(0.9, ...hits.map(hit => hit == null ? 1 : Math.floor(hit * 10) / 10));
  const hitY = (hit: number) => height * (1 - hit) / (1 - floor);
  const path = hits.map((hit, i) => hit == null ? "" :
    `${hits[i - 1] == null ? "M" : "L"}${places[i]},${hitY(hit)}`).join(" ");

  // Byte rates are per second, token rates per minute.
  const factor = day ? 1 : Math.max(1, (points[0].end - start) / 1000) / (bytes ? 1 : 60);
  const lines = series.map((line) => ({ ...line, values: line.values.map((value) => value / factor) }));
  const leaders = points.map((_, i) =>
    lines.reduce<TrendSeries | undefined>((most, line) => (most && most.values[i] >= line.values[i] ? most : line), undefined),
  );
  // A stack is as high as the total of the hour, which counts a message of several models once.
  const heights = points.map(({ stats }, i) =>
    day && !grouped ? quantity(stats, metric)
      : !day ? lines.reduce((sum, { values }) => sum + values[i], 0)
      : (leaders[i]?.values[i] ?? 0));
  const peak = Math.max(...heights);
  if (!day && peak > 0) held.current = Math.max(held.current, trendCeiling(peak));
  const top = day ? Math.max(1, peak * 1.1) : Math.max(held.current, trendCeiling(peak));
  const least = Math.min(...lines.flatMap(({ values }) => values).filter((value) => value > 0));
  const scale = logarithmic && Number.isFinite(least) ? logScale(top, least) : { top, decades: 0 };
  const y = (value: number) => height * (1 - trendHeight(value, scale));

  const format = (value: number) => {
    if (metric === "Active time") return minutes(Math.round(value));
    if (value > 0 && value < 1) return Number(value.toPrecision(2)) + (bytes ? " B" : "");
    return bytes ? shortBytes(Math.round(value)) : compact(Math.round(value), 4);
  };
  const dated = !day && span > DAY;
  const seconds = !day && span < 300_000;
  const units = day ? count - 1 : Math.floor(span / (dated ? DAY : seconds ? 1000 : 60_000));
  const steps = Math.max(0, Math.min(5, units, Math.floor((width - 29) / (seconds ? 62 : dated ? 52 : 42))));

  const pick = (share: number) => clamp(Math.floor(share * count), 0, count - 1);
  const cursor = pointer === null ? heights.indexOf(peak) : pick(pointer);
  const x = places[cursor];
  const value = heights[cursor];
  const leader = leaders[cursor];
  const moment = points[cursor].start;
  const half = Math.min(width / 2, 170);
  const chip = {
    className: "chip digits glass-panel",
    style: { left: day ? LEFT + clamp(x, half, width - half) : "50%" },
    children:
      (dated ? shortDay(new Date(moment)) + "  " : "") +
      clockTime(moment, !day && !dated) +
      "  ·  " +
      (!day
        ? "Hit " + percent(hits[cursor], 1) + "  ·  " + lines.map(({ name, values }) => `${name} ${format(values[cursor])}`).join("  ·  ")
        : (day && !grouped ? "" : (leader?.name ?? "") + "  ") + format(value)) +
      (day ? "  ↗" : bytes ? "/s" : "/min"),
  };
  const shown = (day && value > 0) || pointer !== null;

  return (
    <>
      <svg className="digits" fill="var(--secondary-ink)" fontSize={11} aria-hidden="true">
        <g transform={`translate(${LEFT} ${plotTop(day)})`}>
          {[0, 1, 2, 3, 4].map((quarter) => {
            const at = (height * quarter) / 4;
            return (
              <g key={quarter}>
                <path className="rule" d={`M0,${at}h${width}`} />
                <text x={-8} y={at + 4} textAnchor="end">{format(trendTick(quarter, scale))}</text>
              </g>
            );
          })}
          {Array.from({ length: steps + 1 }, (_, i) => {
            const fraction = i / Math.max(1, steps);
            const ms = day ? points[Math.floor((count - 1) * fraction)].start : start + Math.floor(span * fraction);
            return <text key={i} x={12 + fraction * (width - 29)} y={height + 18} textAnchor="middle">
              {dated ? shortDay(new Date(ms)) : clockTime(ms, seconds)}
            </text>;
          })}
          {points.map((point, i) => (
            <Bars key={point.start} lines={lines} index={i} stack={grouped ? undefined : heights[i]}
              slot={width / count} height={height} y={y} />
          ))}
          {!day && <>
            {[0, 0.5, 1].map(k => (
              <text key={k} fill="var(--aqua)" x={width + 5} y={height * k + 4}>{percent(1 - k * (1 - floor))}</text>
            ))}
            <g fill="none" strokeLinecap="round" strokeLinejoin="round">
              <path d={path} stroke="var(--pane)" strokeWidth={4} />
              <path d={path} stroke="var(--aqua)" strokeWidth={2} />
            </g>
            {hits.map((hit, i) => hit != null && hits[i-1] == null && hits[i+1] == null &&
              <circle key={i} cx={places[i]} cy={hitY(hit)} r={2.5} fill="var(--aqua)" />)}
          </>}
          {shown && (
            <>
              <path className="rule cursor" d={`M${x},0v${height}`} />
              <circle cx={x} cy={y(value)} r={4} fill={leader?.color ?? "var(--aqua)"} />
            </>
          )}
          <rect
            width={width}
            height={height}
            fill="transparent"
            onPointerMove={({ clientX, currentTarget }) => {
              const { left, width: wide } = currentTarget.getBoundingClientRect();
              setPointer((clientX - left) / wide);
            }}
            onPointerLeave={() => setPointer(null)}
            onClick={() => onDrill?.(points[cursor])}
          />
        </g>
      </svg>
      {shown && (day ? <button {...chip} onClick={() => onDrill(points[cursor])} /> : <span {...chip} />)}
    </>
  );
}

function Bars({ lines, index, stack, slot, height, y }: {
  lines: TrendSeries[];
  index: number;
  /** The total of the hour. Without it the bars stand side by side. */
  stack?: number;
  slot: number;
  height: number;
  y: (value: number) => number;
}) {
  const stacked = stack !== undefined;
  const sum = lines.reduce((total, { values }) => total + values[index], 0);
  const fit = stacked && sum ? stack / sum : 1;
  const width = slot * (stacked ? 0.68 : 0.76 / lines.length);
  let base = 0;
  return lines.map(({ name, color, values }, i) => {
    const low = stacked ? y(base) : height;
    base = (stacked ? base : 0) + values[index] * fit;
    const bottom = y(base);
    const tall = low - bottom;
    const x = slot * (index + (stacked ? 0.16 : 0.12)) + (stacked ? 0 : i * width);
    return tall > 0 && <rect key={name} x={x} y={bottom} width={width} height={tall} rx={stacked ? 2 : 0.5} fill={color} />;
  });
}
