import { fixed } from "../../shared/format";
import { textWidth } from "../../shared/size";
import type { UsageTrendPoint } from "../../shared/types";
import { amountOf, amountText, type Unit } from "./limits";

type Size = NonNullable<UsageTrendPoint["size"]>;

export function changeText(size: Size, unit: Unit) {
  const delta = unit === "tokens" ? size.tokenChange : size.usdChange;
  if (delta === null) return null;
  return (delta < -0.05 ? "−" : delta >= 0.05 ? "+" : "") + fixed(Math.abs(delta), 1) + "%";
}

/** The gold line has its own scale. Keep one observation for the partial interval at the left edge. */
export function LimitTrend({ points, start, now, unit, plan }: {
  points: UsageTrendPoint[];
  start: number;
  now: number;
  unit: Unit;
  plan: { width: number; bars: number; bottom: number; x: (time: number) => number };
}) {
  const first = points.findIndex((p) => p.time >= start);
  if (first < 0) return null;
  const visible = points.slice(first > 0 && points[first].time > start ? first - 1 : first);
  const amounts = visible.flatMap((p) => p.size ? [amountOf(p.size, unit)] : []);
  if (!amounts.length) return null;
  const peak = Math.max(...amounts);
  const { bars, bottom, width, x } = plan;
  // Share zero with the bars and leave room for the live marker above the peak.
  const level = (size: Size) => peak > 0 ? bottom - amountOf(size, unit) / peak * (bottom - bars) * 0.9 : bottom;
  const path = visible.map(({ time, size }, i) => {
    if (!size) return "";
    const command = visible[i - 1]?.size ? "L" : "M";
    return command + x(Math.max(start, time)).toFixed(2) + " " + level(size).toFixed(2);
  }).join("");
  const last = visible.at(-1)!;
  const end = (size: Size) => {
    const value = amountText(size, unit), change = changeText(size, unit);
    const left = x(now) + 9, y = level(size), right = left + textWidth(value, 12, 600) + 14;
    const label = change && change + " · 24h";
    const fits = label && right + textWidth(label, 11) < width;
    const other = y + (y < (bars + bottom) / 2 ? 15 : -15);
    return (
      <g data-current-estimate="" fill="var(--gold)">
        <circle cx={x(now)} cy={y} r={3.6} stroke="var(--pane)" strokeWidth={1.3} />
        <text x={left} y={y} fontSize={12} fontWeight={600}>{value}</text>
        {label && <text x={fits ? right : left} y={fits ? y : other} fontSize={11} fill="var(--secondary-ink)">{label}</text>}
      </g>
    );
  };
  return (
    <g data-estimate="7d" fill="none" strokeLinejoin="round" strokeLinecap="round">
      <path d={path} stroke="var(--pane)" strokeWidth={4} />
      <path d={path} stroke="var(--gold)" strokeWidth={2} />
      {last.time === now && last.size && end(last.size)}
    </g>
  );
}
