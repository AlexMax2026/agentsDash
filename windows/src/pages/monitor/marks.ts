import type { LaneState, LiveLane } from "../../shared/types";
import type { TimeAxis } from "./axis";
import { ANSWER, RUN, type Cell } from "./words";

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Where a line of the timeline draws what. The server works above the middle line and this PC below it, so the
 * place says where and the color says what.
 */
export interface Marks {
  height: number;
  /** A line for one kind of work has no other side, so its bars stand at the bottom. */
  alone: boolean;
  middle: number;
  /** By kind of wait. */
  bars: Box[][];
  /** Answers in progress. What the model does shows once they are complete. */
  open: Box[];
  /** Since when it is your turn, with a dot where the last turn ended if that is on the axis. */
  rest?: { line: Box; stop: number | null; failed: boolean };
  late: { box: Box; stalled: boolean }[];
  held?: Box;
  failures: Box[];
  prompts: number[];
}

export const boxPath = (list: Box[]) =>
  list.map(({ x, y, width, height }) => `M${x} ${y}h${width}v${height}h${-width}z`).join("");

const LINE = 0.8;
/** The radius of the dot where a turn ended. */
export const STOP = 2.8;

/** A session with its subagents, one kind of its work, or one subagent. */
export function marksOf(
  { cells, failures, state, wait: only }: { cells: Cell[]; failures: number[]; state?: LaneState | null; wait?: number },
  { clock: { seen }, start, x }: TimeAxis,
  height: number,
): Marks {
  const small = height < 30;
  const alone = only !== undefined;
  const middle = alone ? height - 5 : small ? height / 2 : 23;
  const full = alone ? 13 : small ? 8 : 14;
  const gap = alone || small ? 0 : 0.6;
  const marks: Marks = { height, alone, middle, bars: [[], [], [], [], []], open: [], late: [], failures: [], prompts: [] };
  const box = (wait: number, left: number, right: number, tall: number, above = 0): Box => ({
    x: left,
    y: wait === RUN && !alone ? middle + LINE + gap : middle - gap - above - tall,
    width: right - left,
    height: tall,
  });

  for (const [from, to, ...thousandths] of cells) {
    if (to !== null && to <= start) continue;
    const left = x(from);
    const right = Math.max(left + 1, x(to ?? seen));
    const share = (wait: number) => thousandths[wait] / 1000;
    if (share(ANSWER) > 0.98) {
      if (alone && only !== 0) continue;
      // Columns in which every thread waits for the model join into one outline.
      const last = marks.open.at(-1);
      if (last && left - (last.x + last.width) < 1) last.width = right - last.x;
      else marks.open.push({ x: left, y: middle - full, width: right - left, height: full });
    } else if (alone) {
      const tall = (share(only) + (only === 0 ? share(ANSWER) : 0)) * full;
      if (tall > 0.3) marks.bars[only].push(box(only, left, right, Math.max(1, tall)));
    } else {
      let above = 0;
      for (const wait of [0, 1, 2, ANSWER, RUN]) {
        const tall = share(wait) * full;
        // An answer in progress next to other work only fits as a plain bar.
        if (tall < (wait === ANSWER ? 1 : 0.2)) continue;
        marks.bars[wait].push(box(wait, left, right, tall, above));
        above += tall;
      }
    }
  }

  if (!alone || only === RUN) {
    const tall = alone ? 3 : small ? 2 : 4;
    const y = Math.min(alone ? middle + 1 : middle + full + 2, height - tall);
    marks.failures = failures
      .filter((time) => time >= start && time <= seen)
      .map((time) => ({ x: x(time) - 1, y, width: 2, height: tall }));
  }
  if (!state) return marks;
  const { count, late, phase, since, tool } = state;
  if (phase === "approval" || phase === "question") {
    const left = x(since);
    marks.held = { x: left, y: middle - full, width: Math.max(2, x(seen) - left), height: alone ? full : 2 * full };
  } else if (late && (["model", "tool", "stalled"].includes(phase) || (phase === "agents" && !count))) {
    // An open step turns gold when it is slow and red when it is stalled, on the side it waits for.
    const [slow, stalled] = late.map((time) => since + time);
    for (const [from, to] of [[slow, stalled], [stalled, Infinity]]) {
      if (seen <= from || to <= start) continue;
      const left = x(from);
      const right = Math.max(left + 1, x(Math.min(to, seen)));
      marks.late.push({ box: box(tool ? RUN : ANSWER, left, right, full), stalled: from === stalled });
    }
  }
  return marks;
}

export function laneMarks({ state, timeline }: LiveLane, axis: TimeAxis, height: number): Marks {
  const { clock, start, width, x } = axis;
  const marks = marksOf({ cells: timeline?.cells ?? [], failures: timeline?.failures ?? [], state }, axis, height);
  const failed = state.phase === "error";
  if (timeline?.rest != null && (state.group === "yours" || failed)) {
    const left = x(timeline.rest);
    marks.rest = {
      line: { x: left, y: marks.middle - 0.4, width: Math.max(1, x(clock.seen) - left), height: 1.6 },
      stop: left > 0 ? Math.min(left, width - 2 * STOP) + STOP : null,
      failed,
    };
  }
  marks.prompts = (timeline?.prompts ?? []).flatMap(([time]) => (time > start && time <= clock.seen ? x(time) : []));
  return marks;
}
