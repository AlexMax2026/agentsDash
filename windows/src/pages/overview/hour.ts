// The last hour of this PC by minute, with the same points and times as the Live chart.
import { inAgentOrder } from "../../shared/rules";
import type { PcReading } from "../../shared/types";

export const POINTS = 60;
export const MINUTE = 60_000;
/** The samples of an hour, one every five seconds. */
export const READINGS = 720;

/** The averages of a minute. `last` has what does not average, such as memory. */
export interface Minute {
  last: PcReading;
  cpu: number;
  agents: Record<string, number>;
  gpu: number | null;
  disk: PcReading["disk"];
  download: number;
  upload: number;
}

export interface Hour {
  /** Null where nothing was measured, such as before the start or during sleep. */
  minutes: (Minute | null)[];
  /** The last minute up to now. Null when the latest reading is too old to say anything about now. */
  now: Minute | null;
}

const mean = (values: number[]) => values.reduce((sum, value) => sum + value, 0) / values.length;

function average(readings: PcReading[]): Minute {
  const agents: Record<string, number> = {};
  for (const reading of readings) {
    for (const [app, { cpu }] of Object.entries(reading.agents)) {
      agents[app] = (agents[app] ?? 0) + cpu / readings.length;
    }
  }
  const gpu = readings.map((reading) => reading.gpu).filter((value) => value !== null);
  const disks = readings.map((reading) => reading.disk).filter((value) => value !== null);
  return {
    last: readings[readings.length - 1],
    cpu: mean(readings.map((reading) => reading.cpu)),
    agents,
    gpu: gpu.length ? mean(gpu) : null,
    disk: disks.length
      ? { read: mean(disks.map((disk) => disk.read)), write: mean(disks.map((disk) => disk.write)) }
      : null,
    download: mean(readings.map((reading) => reading.download)),
    upload: mean(readings.map((reading) => reading.upload)),
  };
}

/** `end` is the time of the last point. */
export function pcHour(readings: PcReading[], end: number): Hour {
  const groups: PcReading[][] = Array.from({ length: POINTS }, () => []);
  for (const reading of readings) {
    // A reading can be a moment newer than the axis.
    const point = POINTS - 1 - Math.floor(Math.max(0, end - reading.time) / MINUTE);
    if (point >= 0) groups[point].push(reading);
  }
  const recent = readings.slice(-12).filter(({ time }) => end - time < MINUTE);
  const latest = recent.at(-1);
  return {
    minutes: groups.map((group) => (group.length ? average(group) : null)),
    now: latest && end - latest.time < MINUTE / 2 ? average(recent) : null,
  };
}

export function busyAgents({ minutes }: Hour): string[] {
  return inAgentOrder(
    minutes.flatMap((minute) => (minute ? Object.keys(minute.agents).filter((app) => minute.agents[app] >= 0.01) : [])),
  );
}

/** Where a load turns from idle to normal, from normal to high, and from high to critical. */
export interface LoadScale {
  normal: number;
  elevated: number;
  high: number;
}
export const PROCESSOR: LoadScale = { normal: 0.2, elevated: 0.6, high: 0.85 };
export const MEMORY: LoadScale = { normal: 0.4, elevated: 0.75, high: 0.9 };

export function loadInk({ normal, elevated, high }: LoadScale, share: number): string {
  if (share < normal) return "var(--load-ice)";
  if (share < elevated) return "var(--load-cyan)";
  return share < high ? "var(--gold)" : "var(--danger)";
}

/** A smooth path that never rises above a peak or falls below a low. */
export function curve(points: [number, number][]): string {
  const at = (x: number, y: number) => `${x.toFixed(2)} ${y.toFixed(2)}`;
  const start = "M" + at(...points[0]);
  const rises = points.slice(1).map(([, y], i) => y - points[i][1]);
  if (!rises.length) return start;
  const slopes = points.map((_, i) => {
    if (i === 0) return rises[0];
    if (i === points.length - 1) return rises[i - 1];
    const [a, b] = [rises[i - 1], rises[i]];
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
  });
  return rises.reduce((path, _, i) => {
    const [[ax, ay], [bx, by]] = [points[i], points[i + 1]];
    const third = (bx - ax) / 3;
    return `${path}C${at(ax + third, ay + slopes[i] / 3)} ${at(bx - third, by - slopes[i + 1] / 3)} ${at(bx, by)}`;
  }, start);
}
