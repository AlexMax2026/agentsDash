import { clockTime, compact, countLabel, duration, fixed } from "../../shared/format";
import { shortModelName } from "../../shared/rules";
import type { LiveLane, LiveTimeData, LiveTip, SeriesTone } from "../../shared/types";
import type { TimeAxis } from "./axis";
import { usageText, type LiveUsage } from "./usage";
import { ANSWER, lastPrompt, turnCost, turnWork, waitLength, WAITS, type Line } from "./words";

/** What the pointer is over, in words. */
export interface Reading {
  wait?: number | null;
  title: string;
  time?: string;
  parts?: { wait: number; text: string }[];
  lines?: string[];
  failures?: string[];
  usage?: { title: string; models: { name: string; tone: SeriesTone; text: string }[] };
  turn?: { prompt: string; totals: string[]; split: number[] };
  /** The time it is about, to mark it in the row. */
  span?: [from: number, until: number];
}

export function laneReading(lane: LiveLane, time: number, axis: TimeAxis): Reading {
  const { timeline } = lane;
  if (!timeline) return { title: "No activity" };
  const reading = tipReading(timeline.tips, time, timeline.estimated, axis) ?? { title: "No activity" };
  const busy = timeline.crew.filter(([start, end]) => start <= time && time <= (end ?? Infinity)).length;
  if (busy) reading.lines = [...(reading.lines ?? []), countLabel(busy, "subagent") + " at work"];
  return { ...reading, turn: turnReading(lane, time, axis) };
}

export const lineReading = ({ estimated, name, tips }: Line, time: number, axis: TimeAxis): Reading =>
  tipReading(tips, time, estimated, axis) ?? { title: "No activity", lines: [name] };

export function chartReading({ columns, step }: LiveTimeData, usage: LiveUsage, moment: number, axis: TimeAxis): Reading {
  const at = Math.floor(moment / step) * step;
  const shares = (columns.find(([start]) => start === at)?.slice(1) ?? []).map((share) => share / 1000);
  const working = shares.reduce((total, share) => total + share, 0);
  const busy = working >= 0.05;
  const count = fixed(working, 1, 0);
  const column = usage.columns.find(({ start, total }) => start === at && total > 0);
  const [start, end] = [Math.max(axis.start, at), Math.min(axis.clock.now, at + step)];
  return {
    title: busy ? `${count} ${count === "1" ? "session" : "sessions"} at work` : "Idle",
    time: clockTime(start) + " – " + clockTime(end),
    parts: busy
      ? shares.flatMap((share, wait) => (share >= 0.05 ? { wait, text: fixed(share, 1) } : []))
      : [],
    usage: column && {
      title: usage.priced ? "≈ " + usageText(usage, column.total) : usageText(usage, column.total) + " tokens",
      // In the order of the stack, from the top.
      models: column.parts.toReversed().map(([i, value]) => {
        const { name, tone } = usage.models[i];
        return { name: shortModelName(name), tone, text: usageText(usage, value) };
      }),
    },
    span: busy || column ? [start, end] : undefined,
  };
}

function tipReading(tips: LiveTip[], at: number, estimated: boolean, { clock: { seen }, start: first }: TimeAxis): Reading | null {
  // The last moment belongs to what goes on now.
  const time = Math.min(at, seen - 1);
  const tip = tips.findLast(({ from }) => from <= time);
  if (!tip || time >= (tip.to ?? Infinity)) return null;
  const { start, wait } = tip;
  const title = tip.title ?? "";
  const end = Math.min(tip.end ?? seen, seen);
  if (start == null) return { title, time: "Until " + clockTime(end), span: [first, end] };
  if (start > end) return null;
  const length = duration(end - start);
  const step = wait == null ? null : WAITS[wait];
  return {
    wait,
    title: step
      ? `${step.title} · ${waitLength(wait!, end - start, estimated)}`
      : tip.parts
        ? length + " " + title
        : title + " · " + length,
    time: end >= seen ? "Since " + clockTime(start) : clockTime(start) + " – " + clockTime(end),
    parts: tip.parts?.map(([wait, percent]) => ({ wait, text: percent + "%" })),
    lines: [...(tip.lines ?? []), ...(wait === ANSWER ? [step!.note] : [])],
    failures: tip.failures ?? [],
    span: [start, end],
  };
}

function turnReading(lane: LiveLane, time: number, { clock: { seen } }: TimeAxis): Reading["turn"] {
  const turn = lane.timeline!.turns.findLast(({ start }) => start <= time);
  if (!turn) return undefined;
  const end = turn.end ?? seen;
  const name = turn.end == null ? "Turn so far" : time > end ? "Turn before" : "Whole turn";
  const prompt = lastPrompt(lane, turn, time);
  return {
    prompt: !prompt
      ? "Started without a prompt from you"
      : prompt[1]
        ? `“${prompt[1]}”`
        : "Your prompt at " + clockTime(prompt[0]),
    totals: [
      [name, duration(end - turn.start), turnWork(turn)].join(" · "),
      [compact(turn.tokens) + " tokens", turnCost(turn)].filter(Boolean).join(" · "),
    ],
    split: turn.split,
  };
}
