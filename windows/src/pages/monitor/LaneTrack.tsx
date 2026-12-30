import type { TimeAxis } from "./axis";
import { boxPath, STOP, type Box, type Marks } from "./marks";
import { WAITS, type TrackKey } from "./words";

/** Sets `data-mark` and `--shade` fallback so legend hover can dim non-hovered marks. */
const markOf = (key: TrackKey, ink: string = key) => ({ "data-mark": key, fill: `var(--shade, var(--${ink}))` });

export function Outline({ list }: { list: Box[] }) {
  const inside = list.flatMap(({ x, y, width, height }) =>
    width > 2 ? { x: x + 0.5, y: y + 0.5, width: width - 1, height: Math.max(0, height - 1) } : [],
  );
  return (
    <>
      <path data-mark="think" d={boxPath(inside)} fill="none" stroke="var(--shade, var(--think))" />
      <path {...markOf("think")} d={boxPath(list.filter(({ width }) => width <= 2))} />
    </>
  );
}

export const Bars = ({ wait, list }: { wait: number; list: Box[] }) => (
  <path {...markOf(WAITS[wait].key)} d={boxPath(list)} />
);

export function Unknown({ axis: { clock, width, x }, height }: { axis: TimeAxis; height: number }) {
  if (!clock.stale) return null;
  const edge = x(clock.seen);
  return (
    <>
      <rect x={edge} width={width - edge} height={height} fill="url(#unknown)" />
      <rect x={edge - 0.75} width={1.5} height={height} fill="var(--gold)" />
    </>
  );
}

export const Patterns = () => (
  <svg width={0} height={0} aria-hidden="true">
    <defs>
      {([["held", "gold", 6, 2.4], ["unknown", "line", 7, 2.2]] as const).map(([id, ink, gap, width]) => (
        <pattern key={id} id={id} width={gap} height={gap} patternUnits="userSpaceOnUse">
          <path d={`M-1 ${gap + 1}L${gap + 1} -1`} stroke={`var(--${ink})`} strokeWidth={width} />
        </pattern>
      ))}
    </defs>
  </svg>
);

/** What needs the user keeps its color, whatever the legend points at. `line` tells the cursor what it is over. */
export function LaneTrack({ marks, axis, line }: { marks: Marks; axis: TimeAxis; line: string }) {
  const { alone, bars, failures, held, height, late, middle, open, prompts, rest } = marks;
  const you = markOf("you", rest?.failed ? "danger" : "aqua");
  return (
    <div className="lane-track" data-track={line}>
      <svg width={axis.width} height={height} aria-hidden="true">
        {!alone && <rect y={middle} width={axis.width} height={0.8} fill="var(--middle)" />}
        {rest && <path {...you} d={boxPath([rest.line])} />}
        {bars.map((list, wait) => list.length > 0 && <Bars key={wait} wait={wait} list={list} />)}
        {open.length > 0 && <Outline list={open} />}
        {rest && rest.stop !== null && <circle {...you} cx={rest.stop} cy={middle + 0.4} r={STOP} />}
        {late.map(({ box, stalled }) => (
          <path key={String(stalled)} d={boxPath([box])} fill={`var(--${stalled ? "danger" : "gold"})`} />
        ))}
        {held && (
          <>
            <path d={boxPath([held])} fill="url(#held)" />
            <path d={boxPath([{ ...held, width: 2 }])} fill="var(--gold)" />
          </>
        )}
        <path {...markOf("failed", "danger")} d={boxPath(failures)} />
        <path {...markOf("prompt", "primary-ink")} d={prompts.map((x) => `M${x - 3} 1.5h6l-3 4.5z`).join("")} />
        <Unknown axis={axis} height={height} />
      </svg>
    </div>
  );
}
