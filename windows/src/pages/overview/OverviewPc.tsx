import { useContext, useMemo, type ReactNode } from "react";
import type { TipContent } from "../../shared/components/HoverTip";
import { tipOf, useTip } from "../../shared/components/TipLayer";
import { clockTime, gigabytes, percent, transferRate } from "../../shared/format";
import { agentLogoUrl, toneColor } from "../../shared/logos";
import { agentName, inAgentOrder } from "../../shared/rules";
import { useFitting } from "../../shared/size";
import type { PcReading } from "../../shared/types";
import { busyAgents, loadInk, MEMORY, MINUTE, pcHour, POINTS, PROCESSOR, type Hour, type LoadScale, type Minute } from "./hour";
import { HourBars, HourCursor, type HourBand } from "./HourPlot";

type Row = [string, string];
const NOT_MEASURED = "Not measured";
const PRESSURE = {
  1: { name: "Normal", level: 1, ink: "var(--load-cyan)" },
  2: { name: "High", level: 2, ink: "var(--gold)" },
  4: { name: "Critical", level: 3, ink: "var(--danger)" },
};

export function OverviewPc({ readings, end }: { readings: PcReading[]; end: number }) {
  const hour = useMemo(() => pcHour(readings, end), [readings, end]);
  const { point } = useContext(HourCursor);
  const minute = point === null ? hour.now : hour.minutes[point];
  const last = minute?.last;
  const agents = useMemo(() => busyAgents(hour), [hour]);
  const charts = useMemo(
    () => [
      chartOf(hour, "Load", [
        { name: "CPU", value: (m) => m.cpu, load: PROCESSOR },
        { name: "GPU", value: (m) => m.gpu, load: PROCESSOR },
      ]),
      chartOf(hour, "Disk", [
        { name: "Write", value: (m) => m.disk?.write ?? null, tone: "sonnet" },
        { name: "Read", value: (m) => m.disk?.read ?? null, tone: "orchid" },
      ]),
      chartOf(hour, "Network", [
        { name: "Upload", short: "Up", value: (m) => m.upload, tone: "sol" },
        { name: "Download", short: "Down", value: (m) => m.download, tone: "flash" },
      ]),
    ],
    [hour],
  );
  const [load, disk, network] = charts;
  const more = (m: Minute): Row[] => shares(m.cpu, agents.map((app) => [app, m.agents[app] ?? 0]), percent);
  const plot = (chart: Chart, extra?: (m: Minute) => Row[], beside?: ReactNode) => (
    <HourChart
      chart={chart}
      now={hour.now}
      minute={minute}
      time={(i) => end - (POINTS - 1 - i) * MINUTE}
      minutes={hour.minutes}
      extra={extra}
      beside={beside}
    />
  );

  return (
    <>
      <section className="cell machine">
        <Gauge
          name="CPU"
          value={minute && percent(minute.cpu)}
          share={minute?.cpu}
          scale={PROCESSOR}
          content={() =>
            tipOf("CPU", minute ? [["Processor", percent(minute.cpu)], ...more(minute)] : [["Busy", NOT_MEASURED]])
          }
        />
        <Gauge
          name="GPU"
          note={last?.gpuMemory == null ? null : gigabytes(last.gpuMemory)}
          value={minute && minute.gpu !== null ? percent(minute.gpu) : null}
          share={minute?.gpu}
          scale={PROCESSOR}
          content={() =>
            tipOf("GPU", [
              ["Busy", minute && minute.gpu !== null ? percent(minute.gpu) : NOT_MEASURED],
              ["Memory in use", last?.gpuMemory == null ? NOT_MEASURED : gigabytes(last.gpuMemory)],
            ])
          }
        />
        {plot(load, more, <Shares apps={agents} minute={minute} />)}
      </section>
      <div className="hairline vertical" />
      <section className="cell machine">
        <Gauge
          name="Memory"
          short="Mem"
          value={last && gigabytes(last.memory)}
          share={last && last.memory / last.capacity}
          scale={MEMORY}
          content={() => tipOf("Memory", last ? memoryRows(last) : [["Used", NOT_MEASURED]])}
        />
        <Pressure last={last} />
        {plot(disk)}
        {plot(network)}
      </section>
    </>
  );
}

function shares(total: number, parts: [string, number][], format: (value: number) => string): Row[] {
  const rest = Math.max(0, total - parts.reduce((sum, [, amount]) => sum + amount, 0));
  return [
    ...parts.map(([app, amount]): Row => [agentName(app), format(amount)]),
    ["Everything else", format(rest)],
  ];
}

function memoryRows({ agents, capacity, memory, pressure, swap }: PcReading): Row[] {
  const held = inAgentOrder(Object.keys(agents).filter((app) => agents[app].memory >= capacity / 200));
  return [
    ["Used", `${gigabytes(memory)} of ${gigabytes(capacity)}`],
    ...shares(memory, held.map((app) => [app, agents[app].memory]), gigabytes),
    ["Free", gigabytes(Math.max(0, capacity - memory))],
    ["Swap", gigabytes(swap)],
    ["Pressure", PRESSURE[pressure].name],
  ];
}

function Gauge({ name, short, note, value, share, scale, content }: {
  name: string;
  short?: string;
  note?: string | null;
  value?: string | null;
  share?: number | null;
  scale: LoadScale;
  content: () => TipContent;
}) {
  return (
    <div className="reading" {...useTip()(content)}>
      <div className="head">
        <span className="name" aria-label={name}>
          <span className={short && "full"}>{name}</span>
          {short && <span className="short">{short}</span>}
          {note && <small>{note}</small>}
        </span>
        <b>{value ?? "—"}</b>
      </div>
      <div className="snapshot">
        {share == null ? (
          <span className="missing">{NOT_MEASURED}</span>
        ) : (
          <div className="load">
            <i style={{ width: `${Math.min(1, share) * 100}%`, background: loadInk(scale, share) }} />
          </div>
        )}
      </div>
    </div>
  );
}

function Pressure({ last }: { last?: PcReading }) {
  const now = last && PRESSURE[last.pressure];
  const content = () =>
    tipOf("Memory Pressure", [
      ["Pressure", now?.name ?? NOT_MEASURED],
      ["Memory in use", last ? gigabytes(last.memory) : "—"],
      ["Swap", last ? gigabytes(last.swap) : "—"],
    ]);
  return (
    <div className="reading pressure" {...useTip()(content)}>
      <div className="head">
        <span aria-label="Memory Pressure">
          <span className="full">Memory </span>Pressure
        </span>
      </div>
      <div className="snapshot">
        {now ? (
          <>
            <div className="pressure-level">
              {[1, 2, 3].map((level) => (
                <i key={level} style={level <= now.level ? { background: now.ink } : undefined} />
              ))}
            </div>
            <b>{now.name}</b>
          </>
        ) : (
          <span className="missing">{NOT_MEASURED}</span>
        )}
      </div>
    </div>
  );
}

function Shares({ apps, minute }: { apps: string[]; minute: Minute | null }) {
  const [row, count] = useFitting<HTMLSpanElement>(apps.length, apps.join());
  return (
    <span className="shares" ref={row}>
      {apps.slice(0, count).map((app) => (
        <span key={app} title={agentName(app)}>
          <img src={agentLogoUrl(app)!} width={14} height={14} alt={agentName(app)} />
          {minute ? percent(minute.agents[app] ?? 0) : "—"}
        </span>
      ))}
    </span>
  );
}

interface Direction {
  name: string;
  short?: string;
  value: (minute: Minute) => number | null;
  load?: LoadScale;
  tone?: string;
}
interface Band extends HourBand, Direction {
  high: number | null;
  format: (value: number) => string;
}
interface Chart {
  title: string;
  bands: Band[];
}

// A load goes up to 100%. Opposite transfers share one scale, so that their bars compare.
function chartOf({ minutes }: Hour, title: string, directions: Direction[]): Chart {
  const sides = directions.map((direction) => {
    const values = minutes.map((minute) => minute && direction.value(minute));
    const measured = values.filter((value) => value !== null);
    return { ...direction, values, high: measured.length ? Math.max(...measured) : null };
  });
  const highest = Math.max(...sides.map(({ high }) => high ?? 0));
  return {
    title,
    bands: sides.map((side) =>
      side.load
        ? { ...side, top: 1, peak: side.high, ink: (value) => loadInk(side.load!, value), format: percent }
        : { ...side, top: highest, ink: () => toneColor(side.tone!), format: transferRate },
    ),
  };
}

function HourChart({ chart: { title, bands }, now, minute, minutes, time, extra = () => [], beside }: {
  chart: Chart;
  now: Minute | null;
  minute: Minute | null;
  minutes: (Minute | null)[];
  time: (point: number) => number;
  extra?: (minute: Minute) => Row[];
  beside?: ReactNode;
}) {
  const amount = (band: Band, at: Minute | null) => {
    const value = at && band.value(at);
    return value === null ? null : band.format(value);
  };
  const rows = (at: Minute | null): Row[] => [
    ...bands.map((band): Row => [band.name, amount(band, at) ?? NOT_MEASURED]),
    ...(at ? extra(at) : []),
  ];
  // A load shows its peak beside its name.
  const peaks = bands.filter((band) => !band.load);
  const summary = useTip()(() =>
    tipOf(title, [
      ...rows(now),
      ...peaks.map((band): Row => [
        band.name + " peak",
        band.high === null ? NOT_MEASURED : band.format(band.high),
      ]),
    ]),
  );
  const direction = (index: number) => {
    const band = bands[index];
    const value = minute && band.value(minute);
    return (
      <div className="direction" {...summary}>
        <i style={{ color: value === null && band.load ? undefined : band.ink(value ?? 0) }}>{index ? "↓" : "↑"}</i>
        <span aria-label={band.name}>
          <span className={band.short && "full"}>{band.name}</span>
          {band.short && <span className="short">{band.short}</span>}
        </span>
        {band.load && band.high !== null && <span className="peak">Peak {band.format(band.high)}</span>}
        <b>{amount(band, minute) ?? "—"}</b>
      </div>
    );
  };
  return (
    <div className={beside ? "reading wide" : "reading"}>
      <div className="head" {...summary}>
        <span>{title}</span>
        {beside}
      </div>
      {direction(0)}
      <HourBars
        label={`${title}, ${bands[0].name} above and ${bands[1].name} below, last hour`}
        bands={bands}
        time={time}
        content={(i) => tipOf(clockTime(time(i), false), rows(minutes[i]))}
      />
      {direction(1)}
    </div>
  );
}
