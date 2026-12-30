import type { LaneState, LiveLane, LiveReport, LiveTimeline, LiveTip } from "../../shared/types";

/**
 * The clocks of two computers differ. The core tells moments of another one by the clock there, and everything on
 * the page counts by the clock here.
 */
export function ownClock(report: LiveReport): LiveReport {
  return { ...report, lanes: report.lanes.map((lane) => (lane.shift ? moved(lane, lane.shift) : lane)) };
}

/** Since when by the clock of its computer. A mark is compared with that. */
export const markOf = ({ shift = 0, state }: LiveLane) => state.since - shift;

function moved(lane: LiveLane, shift: number): LiveLane {
  const later = <T extends number | null | undefined>(time: T) => (time == null ? time : time + shift) as T;
  const span = <T extends [number, number | null, ...number[]]>([start, end, ...rest]: T) =>
    [later(start), later(end), ...rest] as unknown as T;
  const since = <T extends LaneState | null | undefined>(state: T) =>
    (state ? { ...state, since: later(state.since) } : state) as T;
  const tip = (tip: LiveTip): LiveTip =>
    ({ ...tip, from: later(tip.from), to: later(tip.to), start: later(tip.start), end: later(tip.end) });
  const timeline = ({ detail, ...line }: LiveTimeline): LiveTimeline => ({
    ...line,
    prompts: line.prompts.map(([time, text]) => [later(time), text]),
    turns: line.turns.map((turn) => ({ ...turn, start: later(turn.start), end: later(turn.end) })),
    cells: line.cells.map(span),
    failures: line.failures.map(later),
    rest: later(line.rest),
    crew: line.crew.map(span),
    tips: line.tips.map(tip),
    detail: detail && {
      ...detail,
      kinds: detail.kinds.map((kind) => ({ ...kind, state: since(kind.state), tips: kind.tips.map(tip) })),
      agents: detail.agents.map((agent) => ({
        ...agent,
        state: since(agent.state),
        tips: agent.tips.map(tip),
        cells: agent.cells.map(span),
        failures: agent.failures.map(later),
      })),
    },
  });
  return {
    ...lane,
    first: later(lane.first),
    state: since(lane.state),
    turn: lane.turn && span(lane.turn),
    timeline: lane.timeline && timeline(lane.timeline),
  };
}
