import { shortRange } from "../../shared/timeline";
import type { LiveLane, LiveReport } from "../../shared/types";

const MARGIN = 19;

/** The columns of the header, every row and the panel below, so one time axis runs through all. */
export function boardLayout(width: number, height: number) {
  const short = height <= 622;
  // Rounding each gap separately would occasionally shorten the timeline as the window grows.
  const fit = (min: number, n: number, max: number) => Math.max(min, Math.min(max, n));
  const gap = fit(12, width * 0.013, 18);
  const name = fit(234, width * 0.118 + 123, 326);
  const now = fit(190, width * 0.14 + 58, 298);
  const context = fit(56, width * 0.06, 84);
  const used = fit(66, width * 0.068, 94);
  const side = now + context + used + 2 * gap;
  const left = MARGIN + name + gap;
  return {
    short,
    gap,
    name,
    now,
    context,
    used,
    side,
    left,
    track: Math.max(120, Math.round(width - left - gap - side - MARGIN)),
    head: fit(42, height * 0.02 + 32, 56),
    lane: Math.round(fit(42, 43 + (height - 805) / 17, 60)),
    panel: fit(126, height * 0.1 + 72, 194),
  };
}
export type BoardLayout = ReturnType<typeof boardLayout>;

/** The moment that the page describes. Nothing is known about the time between `seen` and `now`. */
export interface Clock {
  now: number;
  seen: number;
  stale: boolean;
}

export function clockOf(
  { now, seen }: Pick<LiveReport, "now" | "seen">,
  at: number,
  { paused, failing }: { paused: boolean; failing: boolean },
): Clock {
  if (paused) return { now, seen, stale: now - seen > 15_000 };
  // A running step goes on between two reads, so the known edge follows the clock.
  const latest = Math.max(at, now);
  const edge = seen === now && !failing && at - now < 60_000 ? latest : seen;
  return { now: latest, seen: edge, stale: latest - edge > 15_000 };
}

export function timeAxis(clock: Clock, minutes: number, width: number, scale = window.devicePixelRatio) {
  const span = minutes * 60_000;
  const start = clock.now - span;
  const pixel = span / (width * scale);
  const first = Math.round(start / pixel);
  return {
    clock,
    minutes,
    width,
    start,
    // Every moment keeps its own pixel, so bars leave no seams and keep their width while they move.
    x: (time: number) => Math.min(width, Math.max(0, (Math.round(time / pixel) - first) / scale)),
    time: (x: number) => start + Math.trunc((x / width) * span),
  };
}
export type TimeAxis = ReturnType<typeof timeAxis>;

/** Nothing is known of a session after the last report of its computer. */
export function knownFor({ asOf, stale }: LiveLane, axis: TimeAxis): TimeAxis {
  if (!stale || asOf == null) return axis;
  return { ...axis, clock: { ...axis.clock, seen: Math.min(axis.clock.seen, asOf), stale: true } };
}

export function ticksOf({ clock, minutes, x }: TimeAxis) {
  return [4, 3, 2, 1].map((quarter) => {
    const seconds = minutes < 4 ? minutes * 15 * quarter : Math.floor((minutes * quarter + 2) / 4) * 60;
    const amount = seconds % 60 ? seconds + "s" : shortRange(seconds / 60);
    return { label: amount + (quarter === 4 ? " ago" : ""), x: x(clock.now - seconds * 1000) };
  });
}
