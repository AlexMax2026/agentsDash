import { compact } from "../format";
import { highestPeriod, periodLabel, type Periods } from "../periods";
import { useSize } from "../size";
import { tipOf, useTip } from "./TipLayer";

/** Tokens over time. Heights use the square root of a value, so small periods stay visible beside `peak`. */
export function PeriodBars({ periods, values, peak, name, color }: {
  periods: Periods;
  values: (number | null)[];
  peak: number;
  name: string;
  color: string;
}) {
  const tip = useTip();
  const [ref, { width, height }] = useSize<HTMLSpanElement>();
  const slot = width / values.length;
  const bar = slot - (slot < 3 ? 0.4 : slot < 8 ? 0.7 : 2);
  let used = "";
  let idle = "";
  if (width) {
    values.forEach((value, i) => {
      const tall = value && peak ? Math.min(height, Math.max(1.5, height * Math.sqrt(value / peak))) : 0;
      const box = (top: number) => `M${(i * slot).toFixed(2)} ${height}v${(-top).toFixed(2)}h${bar.toFixed(2)}V${height}z`;
      if (tall) used += box(tall);
      else idle += box(1);
    });
  }
  return (
    <span
      ref={ref}
      className="period-bars"
      role="img"
      aria-label={`${periods.title}. ${highestPeriod(periods, values)}`}
      {...tip(({ clientX, currentTarget }) => {
        const at = Math.floor((clientX - currentTarget.getBoundingClientRect().left) / slot);
        const i = Math.min(values.length - 1, Math.max(0, at));
        return tipOf(periodLabel(periods, i), [[name, compact(values[i] ?? 0) + " tokens"]]);
      })}
    >
      <svg aria-hidden="true">
        <path d={idle} fill="var(--line)" />
        <path d={used} fill={color} />
      </svg>
    </span>
  );
}
