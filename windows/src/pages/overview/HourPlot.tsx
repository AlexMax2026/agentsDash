import { createContext, useContext, useId, useMemo, type MouseEvent, type ReactNode } from "react";
import type { TipContent } from "../../shared/components/HoverTip";
import { useTip } from "../../shared/components/TipLayer";
import { clockTime, compact } from "../../shared/format";
import { toneColor } from "../../shared/logos";
import { useSize } from "../../shared/size";
import type { OverviewPace } from "../../shared/types";
import { curve, POINTS } from "./hour";

/** The minute under the pointer. All charts of the last hour mark it together. */
export const HourCursor = createContext<{ point: number | null; mark: (point: number | null) => void }>({
  point: null,
  mark: () => {},
});

export const tokenRate = (value: number) => compact(Math.round(value));

function useMinuteTip(pointAt: (x: number) => number, content: (point: number) => TipContent) {
  const { mark } = useContext(HourCursor);
  const at = ({ clientX, currentTarget }: MouseEvent) =>
    Math.min(POINTS - 1, Math.max(0, pointAt(clientX - currentTarget.getBoundingClientRect().left)));
  const { onMouseMove, onMouseLeave } = useTip()((event) => content(at(event)));
  return {
    onMouseMove: (event: MouseEvent) => {
      mark(at(event));
      onMouseMove(event);
    },
    onMouseLeave: () => {
      mark(null);
      onMouseLeave();
    },
  };
}

function TimeTicks({ width, y, x, time }: {
  width: number;
  y: number;
  x: (point: number) => number;
  time: (point: number) => number;
}) {
  const inside = width >= 200 ? [20, 40] : width >= 115 ? [30] : [];
  return (
    <>
      <text y={y}>{clockTime(time(0), false)}</text>
      {inside.map((point) => (
        <text key={point} x={x(point)} y={y} textAnchor="middle">
          {clockTime(time(point), false)}
        </text>
      ))}
      <text x={width} y={y} textAnchor="end">
        Now
      </text>
    </>
  );
}

const ABOVE = 17;
const BELOW = 19;
const RIGHT = 5;

/** A line for each model. The amount of the highest peak is above the plot, the times are below it. */
export function LiveLines({ pace, time, content, open }: {
  pace: OverviewPace;
  time: (point: number) => number;
  content: (point: number) => TipContent;
  open: () => void;
}) {
  const fade = useId();
  const [box, { width, height }] = useSize<HTMLButtonElement>();
  const { point: selected } = useContext(HourCursor);
  const { known, lines, peak } = pace;
  const step = (width - RIGHT) / (POINTS - 1);
  const bottom = Math.max(ABOVE + 1, height - BELOW);
  const x = (point: number) => step * point;
  const y = (value: number) => bottom - (value * (bottom - ABOVE)) / (peak?.value ?? 1);
  const drawn = useMemo(() => {
    if (!width || !known) return null;
    const now = POINTS - 1;
    const label = peak && tokenRate(peak.value);
    // The largest line comes first and is drawn last.
    return (
      <>
        {[...lines].reverse().map((line, index) => {
          const ink = toneColor(line.tone);
          const gradient = fade + index;
          const path = curve(line.values.slice(0, known).map((value, point) => [x(point), y(value)]));
          const last = known === POINTS ? line.values[now] : 0;
          return (
            <g key={line.model} fill={ink}>
              <linearGradient id={gradient} gradientUnits="userSpaceOnUse" x2={0} y1={ABOVE} y2={bottom}>
                <stop stopColor={ink} stopOpacity={0.22} />
                <stop offset={1} stopColor={ink} stopOpacity={0} />
              </linearGradient>
              <path d={`${path}L${x(known - 1)} ${bottom}H0Z`} fill={`url(#${gradient})`} />
              <path d={path} className="line" stroke={ink} />
              {peak && line.values[peak.point] === peak.value && <circle cx={x(peak.point)} cy={ABOVE} r={2.3} />}
              {last > 0 && (
                <>
                  <circle className="beacon" cx={x(now)} cy={y(last)} r={3} />
                  <circle cx={x(now)} cy={y(last)} r={3} />
                </>
              )}
            </g>
          );
        })}
        {peak && label && (
          <text
            className="strong"
            x={Math.min(Math.max(x(peak.point), label.length * 3.5), width - label.length * 3.5)}
            y={ABOVE - 5}
            textAnchor="middle"
          >
            {label}
          </text>
        )}
      </>
    );
  }, [pace, width, height, fade]);
  return (
    <button
      ref={box}
      className="plot"
      aria-label="Tokens per minute over the last hour. Open Monitor."
      onClick={open}
      {...useMinuteTip((offset) => Math.round(offset / step), content)}
    >
      {width > 0 && (
        <svg aria-hidden="true">
          <rect className="axis" y={bottom} width={width} height={1} />
          <TimeTicks width={width} y={height - 3} x={x} time={time} />
          {drawn}
          {selected !== null && (
            <g className="cursor" transform={`translate(${x(selected)})`}>
              <line y1={ABOVE} y2={bottom} />
              {selected < known &&
                lines.map(({ model, tone, values }) =>
                  values[selected] > 0 ? (
                    <circle key={model} cy={y(values[selected])} r={3} fill={toneColor(tone)} />
                  ) : null,
                )}
            </g>
          )}
        </svg>
      )}
    </button>
  );
}

/** What one direction of a chart shows. */
export interface HourBand {
  values: (number | null)[];
  /** The value at the outer edge. */
  top: number;
  ink: (value: number) => string;
  peak?: number | null;
}

const EDGE = 3;

/** The first band grows upwards and the second one downwards. Both have the same room, and the times are between them. */
export function HourBars({ label, bands, time, content }: {
  label: string;
  bands: HourBand[];
  time: (point: number) => number;
  content: (point: number) => TipContent;
}) {
  const [box, { width, height }] = useSize<HTMLDivElement>();
  const { point: selected } = useContext(HourCursor);
  const step = width / POINTS;
  const middle = height / 2;
  const gap = height >= 80 ? 10 : 8;
  const depth = Math.max(0, middle - gap - EDGE);
  const x = (point: number) => (point + 0.5) * step;
  const sides = [-1, 1].map((side) => ({ side, base: middle + side * gap }));
  const length = (band: HourBand, value: number) => (band.top > 0 ? (depth * value) / band.top : 0);
  const mark = (band: HourBand, side: number, base: number, value: number, more: { cx?: number; r: number }): ReactNode => (
    <circle cy={base + side * length(band, value)} fill={band.ink(value)} {...more} />
  );
  const drawn = useMemo(
    () =>
      bands.map((band, index) => {
        const { side, base } = sides[index];
        const highest = band.peak ? band.values.indexOf(band.peak) : -1;
        return (
          <g key={side}>
            <rect className="axis" y={base - 0.35} width={width} height={0.7} />
            {band.values.map((value, point) => {
              if (!value) return null;
              const size = length(band, value);
              return (
                <rect
                  key={point}
                  x={x(point) - step * 0.35}
                  y={side < 0 ? base - size : base}
                  width={step * 0.7}
                  height={size}
                  fill={band.ink(value)}
                />
              );
            })}
            {band.peak && highest >= 0 && mark(band, side, base, band.peak, { cx: x(highest), r: 2.3 })}
          </g>
        );
      }),
    [bands, width, height],
  );
  return (
    <div
      ref={box}
      className="plot"
      role="img"
      aria-label={label}
      {...useMinuteTip((offset) => Math.floor(offset / step), content)}
    >
      {width > 0 && (
        <svg aria-hidden="true">
          <TimeTicks width={width} y={middle + 4} x={x} time={time} />
          {drawn}
          {selected !== null && (
            <g className="cursor" transform={`translate(${x(selected)})`}>
              {bands.map((band, index) => {
                const { side, base } = sides[index];
                const value = band.values[selected];
                return (
                  <g key={side}>
                    <line y1={base} y2={base + side * depth} />
                    {value !== null && (value > 0 || band.peak !== undefined) &&
                      mark(band, side, base, value, { r: 3 })}
                  </g>
                );
              })}
            </g>
          )}
        </svg>
      )}
    </div>
  );
}
