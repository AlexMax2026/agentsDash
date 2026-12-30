import { memo, useEffect, useId, useMemo, useRef, useState, type PointerEvent, type ReactNode } from "react";
import type { TipContent } from "../../shared/components/HoverTip";
import { useTips } from "../../shared/components/TipLayer";
import {
  clockTime,
  fixed,
  usedBetween,
  intervalUsed,
  limitPeriod,
  midnight,
  shortDay,
  shortDollars,
  weekday,
} from "../../shared/format";
import { agentName } from "../../shared/rules";
import { textWidth, useSize } from "../../shared/size";
import { rangeTitle } from "../../shared/timeline";
import type { UsageAgent, UsageLimit } from "../../shared/types";
import { measuredBars, usageBars, type UsageAxis } from "./axis";
import { changeText, LimitTrend } from "./LimitTrend";
import {
  amountOf,
  amountText,
  briefAmount,
  changeDetails,
  changesBetween,
  groupsOf,
  leftText,
  limitInk,
  limitName,
  moment,
  planName,
  tokenText,
  transition,
  usageDrop,
  usedText,
  type Unit,
} from "./limits";

const TOP = 18;
const GAP = 3;
const AMOUNTS = 16;

/** Where the parts of the chart are. `strip` has the dates, `drops` the percentages below them. */
function planOf(width: number, height: number, { end, start }: UsageAxis) {
  // Both units share one scale so dates stay fixed when switching to API value.
  const left = width < 540 ? 48 : 54;
  const rowHeight = height >= 200 ? 20 : 17;
  const between = 2 * (rowHeight + GAP);
  const room = Math.max(60, height - TOP - between - AMOUNTS);
  const low = TOP + Math.round(room * 0.58);
  const strip = low + GAP;
  const scale = (width - left - 1) / (end - start);
  return {
    width,
    height,
    rowHeight,
    left,
    low,
    strip,
    drops: strip + rowHeight,
    barTop: strip + 2 * rowHeight,
    bars: strip + 2 * rowHeight + GAP,
    bottom: TOP + between + room,
    x: (time: number) => left + (time - start) * scale,
    y: (used: number) => TOP + ((low - TOP) * used) / 100,
    time: (x: number) => start + Math.trunc((x - left) / scale),
  };
}
type Plan = ReturnType<typeof planOf>;

function valuesAt(agent: UsageAgent, { known }: UsageAxis, time: number, unit: Unit): TipContent {
  const { main, short, some } = groupsOf(agent);
  const last = (limits: UsageLimit[]) => limits.findLast(({ start }) => start <= time);
  const left = (limits: UsageLimit[]) => {
    const limit = last(limits);
    const used = limit ? intervalUsed(limit.curve, time) : null;
    if (used === null) return null;
    const share = usedText(100 - used);
    return (share.startsWith("<") ? "" : "about ") + share + " left";
  };
  const rows: TipContent["rows"] = [
    { label: "7d limit", value: left(main) ?? "Not reported", swatch: "var(--primary-ink)" },
  ];
  const shortLeft = left(short);
  if (shortLeft) rows.push({ label: "5h limit", value: shortLeft, swatch: "var(--short)" });
  for (const models of [...new Set(some.map((limit) => limit.models))].sort()) {
    const someLeft = left(some.filter((limit) => limit.models === models));
    if (someLeft) rows.push({ label: models, value: someLeft, swatch: "var(--some)" });
  }
  const point = agent.trend.findLast((p) => p.time <= time);
  if (point) {
    const value = point.size ? amountText(point.size, unit) : "—";
    rows.push({ label: "7d estimate", value, swatch: "var(--gold)", valueColor: "var(--gold)" });
    const change = point.size && changeText(point.size, unit);
    if (change) rows.push({ label: "Change vs 24h ago", value: change });
    rows.push({ label: "Used in last 72h", value: fixed(point.used, 1, 0) + "%" });
  }
  const limit = last(main);
  if (limit && time <= limit.end) rows.push({ label: "Plan", value: planName(agent.app, limit.plan) });
  if (limit && time <= limit.end && limit.start >= known) {
    const spent = usedBetween(agent.slots, limit.start, time);
    const changed = limit.current && agent.change;
    const used = changed ? intervalUsed(limit.curve, time) : null;
    if (used != null) rows.push({ label: "Used since change", value: usedText(Math.max(0, used - limit.baseline)) });
    rows.push(
      { label: changed ? "Tokens since change" : "Tokens in this 7d limit", value: tokenText(spent.tokens) },
      { label: "At API prices", value: amountText(spent, "cost") },
    );
  }
  return { title: moment(time), rows };
}

function valuesBetween({ app, limits, slots }: UsageAgent, from: number, until: number): TipContent {
  const spent = usedBetween(slots, from, until);
  const main = limits.filter((l) => l.main);
  const title = `${moment(from)} to ${moment(until)}`;
  const amounts = [
    { label: "Tokens", value: tokenText(spent.tokens) },
    { label: "At API prices", value: amountText(spent, "cost") },
  ];
  const changes = changesBetween(main, from, until);
  if (changes.length) {
    const edges = [from, ...changes, until];
    const rows = edges.slice(0, -1).map((a, i) => {
      const b = edges[i + 1];
      const plan = main.findLast((l) => l.start < b && l.end > a)?.plan ?? "";
      const name = changes.length === 1 ? (i ? "After" : "Before") : moment(a);
      const label = name + " · " + planName(app, plan);
      const share = usageDrop(main, a, b);
      return { label, value: share == null ? "Not reported" : fixed(share, 1) + "% used", swatch: "var(--primary-ink)" };
    });
    return {
      title,
      rows: [...rows, ...amounts],
      note: "Each percentage uses its own allowance.",
    };
  }
  const drop = usageDrop(main, from, until);
  return {
    title,
    rows: [
      {
        label: "7d limit used",
        value: drop === null ? "Not reported" : `about ${fixed(drop, 1)}%`,
        swatch: "var(--primary-ink)",
      },
      ...amounts,
      { label: "Tokens for 1%", value: drop !== null && drop >= 1 ? tokenText(spent.tokens / drop) : "—" },
    ],
  };
}

/**
 * What is left of each limit and what was used over the same interval.
 *
 *     dates      Now, Resets, Full reset
 *     curves     100% to 0%, with a mark for each line at Now
 *     time       dates or times just below the 0% line
 *     drops      of the 7d limit, by interval
 *     bars       until now
 *     amounts    by interval
 */
export function LimitChart({ agent, axis, unit }: {
  agent: UsageAgent; axis: UsageAxis; unit: Unit;
}) {
  const [box, { width, height }] = useSize<HTMLDivElement>();
  const plan = useMemo(() => planOf(width, height, axis), [width, height, axis]);
  const { hide, show } = useTips();
  // The time under the pointer, or the stretch that was measured.
  const [span, setSpan] = useState<[from: number, until: number] | null>(null);
  const press = useRef<{ x: number; y: number; state: "down" | "dragging" | "done" } | null>(null);

  const clear = () => {
    press.current = null;
    setSpan(null);
    hide();
  };
  useEffect(() => clear, [axis.end - axis.start]);
  useEffect(() => hide(), [unit, hide]);

  const timeAt = (x: number) => Math.min(axis.now, Math.max(axis.start, plan.time(x)));
  const follow = (event: PointerEvent) => {
    const held = press.current;
    if (held?.state === "done") return;
    if (held && Math.hypot(event.clientX - held.x, event.clientY - held.y) >= 3) held.state = "dragging";
    const left = box.current!.getBoundingClientRect().left;
    const pointer = event.clientX - left;
    const { change } = agent;
    if (held?.state !== "dragging" && change && change.at >= axis.start && Math.abs(pointer - plan.x(change.at)) <= 4) {
      const current = agent.limits.findLast((l) => l.main && l.current);
      if (current) {
        setSpan([change.at, change.at]);
        show(changeDetails(agent.app, change, current), event);
        return;
      }
    }
    const time = timeAt(pointer);
    const other = held?.state === "dragging" ? timeAt(held.x - left) : time;
    const low = Math.min(time, other), high = Math.max(time, other);
    const [from, until] = held?.state === "dragging" ? measuredBars(axis, low, high) : [low, high];
    setSpan([from, until]);
    show(held?.state === "dragging" ? valuesBetween(agent, from, until) : valuesAt(agent, axis, time, unit), event);
  };

  const summary = agent.left.map((limit) =>
    `${limit.models ? limit.models + " " : ""}${limitPeriod(limit.minutes)} limit, ${leftText(limit)} left`,
  );
  const estimate = agent.trend.at(-1)?.size;
  if (estimate) summary.push("7d estimate " + amountText(estimate, unit));
  return (
    <div
      ref={box}
      className="limit-chart"
      role="img"
      aria-label={[`${agentName(agent.app)} limits, ${rangeTitle((axis.end - axis.start) / 60_000, true)}`, ...summary].join(". ")}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        press.current = { x: event.clientX, y: event.clientY, state: "down" };
      }}
      onPointerMove={follow}
      onPointerUp={() => {
        // What was measured stays until the pointer leaves.
        if (press.current?.state === "dragging") press.current.state = "done";
        else clear();
      }}
      onPointerLeave={() => {
        if (!press.current || press.current.state === "done") clear();
      }}
      onPointerCancel={clear}
    >
      {width > 0 && (
        <svg className="digits" aria-hidden="true">
          <Drawing agent={agent} axis={axis} unit={unit} plan={plan} />
          {span && (
            <rect
              className={span[0] < span[1] ? "span" : "cursor"}
              x={plan.x(span[0])}
              y={TOP}
              width={Math.max(0.7, plan.x(span[1]) - plan.x(span[0]))}
              height={plan.bottom - TOP}
            />
          )}
        </svg>
      )}
    </div>
  );
}

const Drawing = memo(function Drawing({ agent, axis, unit, plan }: {
  agent: UsageAgent;
  axis: UsageAxis;
  unit: Unit;
  plan: Plan;
}) {
  const id = useId();
  const { end, now, start } = axis;
  const { main, models, short, some } = groupsOf(agent);
  const { barTop, bars: barHigh, bottom, drops, height, left: edge, low, rowHeight, strip, width, x, y } = plan;
  const here = x(now);

  const days = axis.ticks.slice(0, -1).map((from, i) => {
    const next = axis.ticks[i + 1];
    const room = x(next) - x(from);
    const until = Math.min(now, next);
    const spent = until > from ? usedBetween(agent.slots, from, until) : null;
    const isDay = axis.tick === 1440 || (axis.tick >= 180 && midnight(new Date(from)).getTime() === from);
    return {
      from,
      left: x(from),
      room,
      current: from <= now && now < next,
      name: !isDay ? clockTime(from, false) : room < 52 ? String(new Date(from).getDate()) : weekday(from),
      spent: spent?.tokens ? spent : null,
      drop: spent?.tokens ? usageDrop(main, from, until) : null,
    };
  });
  const spentText = (spent: { tokens: number; usd: number }, room: number) => {
    const text = unit === "tokens" ? tokenText(spent.tokens) : shortDollars(spent.usd);
    return textWidth(text, 11, 600) <= room ? text : briefAmount(amountOf(spent, unit), unit);
  };

  const bars = usageBars(agent.slots, start, now, axis.bar).map(([from, length, tokens, usd]) => ({
    from,
    until: from + length,
    value: amountOf({ tokens, usd }, unit),
  })).filter(({ value }) => value > 0);
  const most = Math.max(...bars.map(({ value }) => value));

  const marks = marksOf(agent, models);
  const shares = Math.max(0, ...marks.map(({ share }) => textWidth(share, 11.5, 600)));
  const names = marks.map(({ name }) => textWidth(name, 11.5));
  const widest = shares + 5 + Math.max(0, ...names);
  // The marks stand in two columns beside Now, or before it when the chart ends too soon.
  const first = here + 10 + widest > width ? here - 10 - widest : here + 10;
  const places = spread(marks.map(({ used }) => y(used)), marks.map(() => 15), [TOP - 0.5, low + 2.5]);

  const dates = datesOf(agent, axis);
  const free: [number, number] = [here + textWidth("Now", 11, 600) / 2 + 8, width - 3];
  const wide = dates.reduce((sum, { name }) => sum + textWidth(name, 11, 600) + 8, -8) > free[1] - free[0];
  // The summary already shows credit expiry. Keep the scheduled reset readable in a narrow chart.
  const titles = wide ? dates.filter(({ ink }) => ink !== "gold") : dates;
  const titlePlaces = spread(
    titles.map(({ time }) => x(Math.min(time, end))),
    titles.map(({ name }) => textWidth(name, 11, 600)),
    free,
    8,
  );
  const current = main.findLast((limit) => limit.current);
  const change = agent.change && agent.change.at >= start ? agent.change : null;
  const at = change ? x(change.at) : 0;
  const available = here - textWidth("Now", 11, 600) / 2 - 10;
  const title = change && [transition(agent.app, change), change.action].find((t) => textWidth(t, 11, 600) <= available - edge);
  const right = title ? Math.min(available, Math.max(edge + textWidth(title, 11, 600), at - 6)) : 0;

  return (
    <>
      <defs>
        {/* Lines leave room for the marks. */}
        <mask id={id + "room"} maskUnits="userSpaceOnUse" x={0} y={0} width={width} height={height}>
          <rect width={width} height={height} fill="white" />
          {marks.map(({ name }, i) => {
            const top = Math.max(places[i] - 8, TOP + 1);
            const foot = Math.min(places[i] + 8, low - 0.5);
            return <rect key={name} x={first - 5} y={top} width={shares + names[i] + 15} height={foot - top} />;
          })}
        </mask>
        <clipPath id={id + "plot"}>
          <rect x={edge} width={width - edge} height={height} />
        </clipPath>
      </defs>

      {/* Nothing is known about tokens after Now. */}
      <rect x={edge} y={strip} width={width - edge} height={rowHeight} rx={4} fill="var(--primary-ink)" fillOpacity={0.07} />
      <rect x={edge} y={barTop} width={here - edge} height={bottom - barTop} fill="var(--aqua)" fillOpacity={0.07} />
      <rect x={edge} y={bottom} width={here - edge} height={1} fill="var(--aqua)" />
      {bars.map(({ from, until, value }) => {
        const tall = Math.max(1, ((bottom - barHigh) * value) / most);
        const wide = Math.max(1, x(until) - x(from) - 1.5);
        return <rect key={from} x={x(from) + 0.7} y={bottom - tall} width={wide} height={tall} fill="var(--aqua)" />;
      })}

      <g mask={`url(#${id}room)`}>
        {[0, 50, 100].map((used) => (
          <rect key={used} x={edge} y={y(used)} width={width - edge} height={0.7} fill="var(--line)" />
        ))}
        {days.slice(1).map(({ from, left }) => (
          <rect key={from} x={left} y={TOP} width={0.7} height={barTop - TOP} fill="var(--line)" />
        ))}
        <g clipPath={`url(#${id}plot)`} fill="none">
          {current && (
            <path
              d={`M${x(current.start)} ${y(current.baseline)}L${x(current.resets)} ${y(100)}`}
              stroke="var(--secondary-ink)"
              strokeWidth={1.3}
              strokeDasharray="1.5 4"
            />
          )}
          {([[short, "short", 1.6], [some, "some", 2], [main, "primary-ink", 3]] as const).map(([limits, ink, weight]) =>
            limits.filter((limit) => limit.end > start && limit.curve.length).map((limit) => (
              <Curve key={ink + limit.models + limit.start} limit={limit} ink={ink} weight={weight} plan={plan} now={now} />
            )),
          )}
          {change && (
            <g stroke="var(--mauve)">
              <path d={`M${at} 16V${low}M${at} ${barTop}V${bottom}`} strokeWidth={1.4} strokeDasharray="3 3" />
              {[change.previous, change.baseline].map((value, i) => (
                <circle key={i} cx={at} cy={y(value)} r={3.3} fill="var(--mauve)" stroke="var(--pane)" strokeWidth={1.2} />
              ))}
            </g>
          )}
          {dates.filter(({ time }) => time <= end).map(({ time, ink }) => (
            <path key={ink + time} d={`M${x(time) - 0.6} ${TOP}V${low}`} stroke={`var(--${ink})`} strokeWidth={1.2} strokeDasharray="2 2.5" />
          ))}
        </g>
      </g>

      {[0, 50, 100].map((used) => (
        <Label key={used} x={edge - 6} y={y(used)} end>{100 - used}%</Label>
      ))}
      {days.map(({ current, drop, from, left, name, room, spent }) => {
        const inset = Math.max(1, Math.min(5, (room - 36) / 2));
        const usable = room - inset * 2;
        const change = drop !== null && drop >= 0.5 ? "−" + Math.round(drop) + "%" : "<1%";
        const size = room < 42 ? 11 : 11.5;
        const amount = spent && spentText(spent, usable);
        return (
          <g key={from}>
            {textWidth(name, 11, current ? 600 : 400) <= usable && (
              <Label x={left + inset} y={strip + rowHeight / 2} ink={current ? "primary-ink" : undefined} strong={current}>{name}</Label>
            )}
            {drop !== null && textWidth(change, size, 600) <= usable && (
              <Label x={left + inset} y={drops + rowHeight / 2} ink="primary-ink" strong size={size}>{change}</Label>
            )}
            {amount && textWidth(amount, 11, 600) <= usable && (
              <Label x={left + inset} y={bottom + 9} ink="aqua" strong>{amount}</Label>
            )}
          </g>
        );
      })}
      {bars.length > 0 && (
        <>
          <Label x={edge - 6} y={barHigh + 3} ink="aqua" strong end>{briefAmount(most, unit)}</Label>
          <Label x={edge - 6} y={bottom - 3} ink="aqua" strong end>0</Label>
        </>
      )}
      {titles.map(({ ink, name, time }, i) => (
        <Label key={ink + time} x={titlePlaces[i]} y={TOP - 10} ink={ink} strong middle>{name}</Label>
      ))}
      {title && (
        <>
          <Label x={right} y={TOP - 10} ink="mauve" strong end>{title}</Label>
          {at - right > 8 && <path d={`M${right + 4} 9H${at}V16`} stroke="var(--mauve)" fill="none" />}
        </>
      )}
      <path d={`M${here} ${TOP}V${low}M${here} ${barTop}V${bottom}`} stroke="var(--primary-ink)" />
      <LimitTrend points={agent.trend} start={start} now={now} unit={unit} plan={plan} />
      <Label x={here} y={TOP - 10} ink="primary-ink" strong middle>Now</Label>
      {marks.map(({ ink, main, name, share, used }, i) => (
        <g key={name}>
          <circle cx={here} cy={y(used)} r={3.5} fill={`var(--${ink})`} stroke="var(--pane)" strokeWidth={1.3} />
          <Label x={first + shares} y={places[i]} ink={main ? ink : ink + "-text"} strong size={11.5} end>{share}</Label>
          <Label x={first + shares + 5} y={places[i]} size={11.5}>{name}</Label>
        </g>
      ))}
    </>
  );
});

function Label({ x, y, ink = "secondary-ink", size = 11, strong, middle, end, children }: {
  x: number;
  y: number;
  ink?: string;
  size?: number;
  strong?: boolean;
  middle?: boolean;
  end?: boolean;
  children: ReactNode;
}) {
  return (
    <text
      x={x}
      y={y}
      fill={`var(--${ink})`}
      fontSize={size}
      fontWeight={strong ? 600 : undefined}
      textAnchor={middle ? "middle" : end ? "end" : undefined}
    >
      {children}
    </text>
  );
}

/** Solid where the client reported it and dashed where the tokens fill a gap. */
function Curve({ limit: { curve, end, endsAtChange }, ink, weight, plan, now }: {
  limit: UsageLimit;
  ink: string;
  weight: number;
  plan: Plan;
  now: number;
}) {
  const color = `var(--${ink})`;
  const at = (time: number, used: number) => `${plan.x(time).toFixed(1)} ${plan.y(used).toFixed(1)}`;
  const places = curve.map(([time, used]) => at(time, used));
  const runs: ReactNode[] = [];
  let from = 0;
  curve.forEach(([, , way], i) => {
    const next = curve[i + 1]?.[2];
    if (!i || (next !== undefined && (next > 0) === (way > 0))) return;
    const dash = way > 0 ? `${weight * 2.4} ${weight * 1.4}` : undefined;
    runs.push(<path key={i} d={"M" + places.slice(from, i + 1).join("L")} strokeDasharray={dash} />);
    from = i;
  });
  return (
    <g stroke={color} strokeWidth={weight} strokeLinejoin="round">
      {runs}
      {/* A single report between two gaps would not show. */}
      {curve.map(([time, used, way], i) =>
        way === 2 && curve[i + 1]?.[2] !== 0 ? (
          <circle key={time} cx={plan.x(time)} cy={plan.y(used)} r={weight * 0.75 + 2.2} fill={color} stroke="none" />
        ) : null,
      )}
      {end <= now && !endsAtChange && (
        <path d={`M${places[places.length - 1]}L${at(end, 0)}`} strokeWidth={Math.min(weight, 1.3)} strokeDasharray="2 2.5" />
      )}
    </g>
  );
}

/** The lines that reach Now with what is left of their limit, from the most to the least left. */
function marksOf({ left, limits }: UsageAgent, mainModels: string) {
  const lines = limits.filter(({ current }) => current);
  return left
    .flatMap((limit) => {
      const line = lines.findLast(({ minutes, models }) => minutes === limit.minutes && models === limit.models);
      const last = line?.curve.at(-1);
      if (!last) return [];
      return {
        name: limitName(limit, mainModels),
        share: leftText(limit),
        ink: limitInk(limit, mainModels),
        main: limit.main,
        used: last[1],
      };
    })
    .sort((a, b) => a.used - b.used || Number(a.main) - Number(b.main));
}

function datesOf({ credits, left }: UsageAgent, { end, now }: UsageAxis) {
  const dates = credits.flatMap(({ expires, title }) =>
    expires !== null && expires > now && expires <= end ? { time: expires, name: title, ink: "gold" } : [],
  );
  const resets = left.find(({ main }) => main)?.resets;
  if (resets && resets > now) {
    dates.push({ time: resets, name: resets > end ? `Resets ${shortDay(new Date(resets))} →` : "Resets", ink: "primary-ink" });
  }
  return dates.sort((a, b) => a.time - b.time);
}

/** Keeps texts in a row apart, in the order given and as close to their places as they fit. */
export function spread(places: number[], sizes: number[], [low, high]: [number, number], gap = 0): number[] {
  const pass = (from: number[], direction: 1 | -1) => {
    const out = [...from];
    let edge = direction > 0 ? low : high;
    for (let i = direction > 0 ? 0 : out.length - 1; i >= 0 && i < out.length; i += direction) {
      out[i] = (direction > 0 ? Math.max : Math.min)(out[i], edge + (direction * sizes[i]) / 2);
      edge = out[i] + direction * (sizes[i] / 2 + gap);
    }
    return out;
  };
  const [a, b] = [pass(pass(places, 1), -1), pass(pass(places, -1), 1)];
  return a.map((place, i) => (place + b[i]) / 2);
}
