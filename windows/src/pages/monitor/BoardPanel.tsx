import { useLayoutEffect, useRef } from "react";
import { behindLabel, brief, clockTime, countLabel, percentages } from "../../shared/format";
import { toneColor } from "../../shared/logos";
import { shortModelName } from "../../shared/rules";
import { useFitting } from "../../shared/size";
import type { Behind, LiveTimeData } from "../../shared/types";
import type { BoardLayout, TimeAxis } from "./axis";
import { Bars, Outline, Unknown } from "./LaneTrack";
import { boxPath, type Box } from "./marks";
import { TrackSwatch, useLights } from "./TrackLegend";
import { comparison, leading, usageText, type LiveUsage } from "./usage";
import { ANSWER, details, KNOWN, RUN, verdictOf, WAITS, type TrackKey } from "./words";

export function BoardPanel({ time, usage, axis, layout, multiple = false, behind }: {
  multiple?: boolean;
  behind?: Behind[];
  time: LiveTimeData;
  usage: LiveUsage;
  axis: TimeAxis;
  layout: BoardLayout;
}) {
  return (
    <div className="board-panel cols">
      <Headings multiple={multiple} behind={behindLabel(behind)} time={time} usage={usage} axis={axis} room={layout.name} />
      <Charts time={time} usage={usage} axis={axis} layout={layout} />
      <Sums multiple={multiple} time={time} />
    </div>
  );
}

function Shrinking({ text, size, least, room }: { text: string; size: number; least: number; room: number }) {
  const heading = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const { parentElement: row, style } = heading.current!;
    for (let fit = size; fit >= least; fit--) {
      style.fontSize = fit + "px";
      if (row!.scrollWidth <= row!.clientWidth) break;
    }
  }, [least, room, size, text]);
  return <b ref={heading}>{text}</b>;
}

function Headings({ time, usage, axis: { clock }, room, multiple, behind }: { multiple: boolean; behind: string; time: LiveTimeData; usage: LiveUsage; axis: TimeAxis; room: number }) {
  const verdict = verdictOf(time, clock);
  const { length, priced, total, unpriced } = usage;
  const help = (behind && behind + ". Later usage there is not here yet.\n") +
    `All sessions and subagents in the last ${length}. The 7-day median covers active periods of the same length. ` +
    "The dashed line marks the median per bar." +
    (unpriced ? ` Without a list price: ${countLabel(unpriced, "model call")}.` : "");
  return (
    <div className="headings digits">
      <div title={`Main bottleneck in the last ${length}. Usual is the 7-day share.`}>
        <span className="secondary">Bottleneck{multiple && " · Local"}</span>
        <div className="heading">
          {verdict.wait !== undefined && <TrackSwatch mark={verdict.wait} />}
          <Shrinking text={verdict.title} size={16} least={12} room={room} />
        </div>
        <span className="cut secondary">
          {clock.stale && clock.seen > 0 ? "As of " + clockTime(clock.seen) : verdict.note}
        </span>
      </div>
      <div>
        <div className="heading">
          <Shrinking text={(priced && total > 0 ? "≈ " : "") + usageText(usage, total)} size={22} least={13} room={room} />
          <span className="spacer" />
          <span className="secondary">{priced ? "API value" : "Tokens"}</span>
        </div>
        {/* Without the last minutes of a computer, the comparison would be too low. */}
        <span className={behind ? "cut gold" : "cut secondary"} title={help}>{behind || comparison(usage)}</span>
      </div>
    </div>
  );
}

function Charts({ time, usage, axis, layout }: {
  time: LiveTimeData;
  usage: LiveUsage;
  axis: TimeAxis;
  layout: BoardLayout;
}) {
  const { clock, width, x } = axis;
  const [top, tall] = [8, Math.round((layout.panel - 40) * 0.4)];
  const bottom = top + tall;
  const middle = top + Math.round(tall * 0.66);
  const [head, foot] = [bottom + 26, layout.panel - 9];
  const y = (value: number) => foot - ((foot - head) * value) / usage.top;
  const place = (start: number) => {
    const left = Math.max(0, x(start) + 1);
    const right = Math.min(x(start + time.step) - 1, x(clock.seen));
    return right > left ? { x: left, width: right - left } : null;
  };

  // The rows of all sessions added up, on the same middle line. The columns count thousandths of a session.
  const server = time.columns.map(([, ...waits]) => waits[0] + waits[1] + waits[2] + waits[ANSWER]);
  const local = time.columns.map(([, ...waits]) => waits[RUN]);
  const unit = Math.min((middle - top) / Math.max(3000, ...server), (bottom - middle) / Math.max(1500, ...local));
  const work: Box[][] = WAITS.map(() => []);
  for (const [start, ...waits] of time.columns) {
    const column = place(start);
    if (!column) continue;
    let above = middle - 0.6;
    for (const wait of [0, 1, 2, ANSWER, RUN]) {
      const height = waits[wait] * unit;
      if (height < 0.3) continue;
      if (wait !== RUN) above -= height;
      work[wait].push({ ...column, y: wait === RUN ? middle + 1.4 : above, height });
    }
  }
  const used: Box[][] = usage.models.map(() => []);
  for (const { parts, start } of usage.columns) {
    const column = place(start);
    if (!column) continue;
    let sum = 0;
    for (const [model, value] of parts) {
      const [low, high] = [y(sum), y(sum + value)];
      // A thin gap keeps two models apart without touching the smallest parts.
      const gap = sum > 0 && low - high > 3 ? 0.8 : 0;
      used[model].push({ ...column, y: high, height: Math.max(1, low - high - gap) });
      sum += value;
    }
  }
  const usual = usage.usual && y(usage.usual.column);
  const name = (text: string, at: number) => <span className="chart-name secondary" style={{ top: at }}>{text}</span>;
  return (
    <div
      className="board-charts"
      data-track="charts"
      role="img"
      aria-label="Session waits and model usage over time"
    >
      <svg width={width} height={layout.panel} aria-hidden="true">
        <rect y={middle} width={width} height={0.8} fill="var(--middle)" />
        {work.map((list, wait) => (wait === ANSWER ? <Outline key={wait} list={list} /> : <Bars key={wait} wait={wait} list={list} />))}
        <rect y={foot} width={width} height={0.7} fill="var(--line)" />
        {used.map((list, i) => <path key={usage.models[i].name} d={boxPath(list)} fill={toneColor(usage.models[i].tone)} />)}
        {usual !== null && usual !== undefined && (
          <path d={`M0 ${usual}H${width}`} stroke="var(--secondary-ink)" strokeWidth={1.2} strokeDasharray="4 3" />
        )}
        <Unknown axis={axis} height={layout.panel} />
      </svg>
      <UsageLegend usage={usage} top={bottom + 6} />
      {name("Server", (top + middle) / 2)}
      {/* What runs is known of this computer alone, also beside others. */}
      {name("Local", (middle + bottom) / 2 + 2)}
      {usual !== null && usual !== undefined && name("median", usual)}
    </div>
  );
}

/** Drops least-used models first when space is narrow. */
function UsageLegend({ usage, top }: { usage: LiveUsage; top: number }) {
  const all = usage.models.length;
  const names = usage.models.map(({ name, total }) => shortModelName(name) + usageText(usage, total));
  const [row, fitting] = useFitting<HTMLDivElement>(all, names.join());
  const count = Math.max(1, fitting);
  return (
    <div className="usage-legend digits" ref={row} style={{ top }}>
      {leading(usage, count).map(({ name, tone, total }) => (
        <span key={name} className="label">
          <i className="dot" style={{ background: toneColor(tone) }} />
          {shortModelName(name)}
          {total > 0 && <span className="secondary">{usageText(usage, total)}</span>}
        </span>
      ))}
      {count < all && <span className="secondary">{all - count} more</span>}
    </div>
  );
}

function Sums({ time, multiple }: { time: LiveTimeData; multiple: boolean }) {
  const { sessions, spent, usual, waits } = time;
  const known = KNOWN.map((wait) => spent[wait]);
  const worked = known.reduce((sum, value) => sum + value, 0);
  const shares = known.map((value) => (worked ? value / worked : 0));
  const whole = percentages(known);
  const widest = Math.max(0.01, ...shares, ...(usual ?? []));
  return (
    <div className="sums digits">
      <div className="sums-head">
        <b>Time breakdown{multiple && " · Local"}</b>
        <span className="spacer" />
        {usual && (
          <span className="label secondary" title="The share over your past 7 days">
            <i className="usual" />
            usual
          </span>
        )}
        {sessions > 0 && <span className="cut secondary">{brief(worked)} in {countLabel(sessions, "session")}</span>}
      </div>
      {KNOWN.map((wait) => (
        <SumLine
          key={wait}
          mark={WAITS[wait].key}
          name={WAITS[wait].title}
          note={WAITS[wait].note}
          bar={[shares[wait] / widest, usual ? usual[wait] / widest : null]}
          details={details(time, wait)}
          time={spent[wait]}
          percent={worked ? whole[wait] : undefined}
        />
      ))}
      <SumLine
        mark="you"
        name="User"
        note="Approvals, questions, and finished turns until your next prompt, up to 45 min each."
        details={[waits.count ? `${countLabel(waits.count, "wait")}, longest ${brief(waits.longest)}` : "no waits"]}
        time={waits.total}
      />
    </div>
  );
}

function SumLine({ mark, name, note, bar, details, time, percent }: {
  mark: TrackKey;
  name: string;
  note: string;
  /** Both as parts of the widest one. */
  bar?: [now: number, usual: number | null];
  /** From the most to the fewest words. */
  details: string[];
  time: number;
  percent?: number;
}) {
  const lights = useLights(mark);
  const fewest = Math.max(0, details.length - 1);
  const [text, spare] = useFitting<HTMLSpanElement>(fewest, details.join("|"));
  const [now, usual] = (bar ?? [0, null]).map((part) => part && part * 38);
  return (
    <div className="sum" title={note} {...lights}>
      <TrackSwatch mark={mark} />
      <span className="sum-name">{name}</span>
      <div className="sum-bar">
        {bar && <i className="bar" style={{ width: `max(1px, ${now}%)`, background: `var(--${mark})` }} />}
        {usual !== null && <i className="usual" style={{ left: `${usual}%` }} />}
        <span
          ref={text}
          className="cut secondary"
          style={{ left: bar ? `calc(${Math.max(now!, usual ?? 0)}% + 8px)` : 0 }}
        >
          {details[fewest - spare]}
        </span>
      </div>
      {brief(time)}
      <b>{percent !== undefined && percent + "%"}</b>
    </div>
  );
}
