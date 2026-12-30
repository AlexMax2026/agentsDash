import { ago, brief, clockTime, countLabel, dollars, duration, number, percentages, shortDay, times } from "../../shared/format";
import type { IconName } from "../../shared/icons";
import { agentName, shortModelName, toolInfo } from "../../shared/rules";
import type { LaneState, LiveLane, LiveTimeData, LiveTip, LiveTurn } from "../../shared/types";
import type { Clock } from "./axis";

/** What the legend and the sums name. The pointer over one name dims everything else in the rows. */
export type TrackKey = "think" | "write" | "edit" | "run" | "you" | "prompt" | "failed";

/** What a session waits for while it works, as the report numbers it. The first four are known once they end. */
export const WAITS: { key: TrackKey; title: string; note: string }[] = [
  {
    key: "think",
    title: "Thinking",
    note: "The model has your request and shows nothing yet: it waits in line, reads the context and reasons.",
  },
  { key: "write", title: "Writing", note: "The model writes a command or a reply." },
  { key: "edit", title: "Editing", note: "The model writes a change to a file. Saving it takes milliseconds." },
  { key: "run", title: "Running", note: "Time spent running commands, tests, file reads and other tools locally." },
  // An answer in progress is thinking until it shows what it is.
  { key: "think", title: "Awaiting model", note: "Thinking or writing shows once the answer is complete." },
];
export const KNOWN = [0, 1, 2, 3];
export const EDIT = 2;
export const RUN = 3;
export const ANSWER = 4;

export const waitLength = (wait: number, time: number, estimated: boolean) =>
  (estimated && wait <= EDIT ? "≈ " : "") + duration(time);

type Group = LaneState["group"];
export const GROUPS: Record<Group, { title: string; icon: IconName; tint: string; note: string }> = {
  needs: { title: "Attention", icon: "hand.raised.fill", tint: "gold", note: "Approvals first, then longest wait" },
  yours: { title: "Ready for input", icon: "text.bubble", tint: "aqua", note: "Longest wait first" },
  working: { title: "Working", icon: "clock", tint: "secondary-ink", note: "By start time" },
  quiet: { title: "Quiet", icon: "minus.circle", tint: "secondary-ink", note: "Idle for 45 min or marked done" },
};
const GROUP_IDS = Object.keys(GROUPS) as Group[];

export const laneId = ({ app, thread }: LiveLane) => app + "/" + thread;
/** Takes back at once what the user no longer wants to see of other computers. */
export function visibleLane(lane: LiveLane, liveWords: boolean): LiveLane {
  if (!lane.origin || lane.origin.here || liveWords) return lane;
  const { state, timeline } = lane;
  return {
    ...lane,
    state: { ...state, summary: "", label: GROUPS[state.group].title, tool: "", subagent: "" },
    // Remote live text is optional. Keep activity counts while dropping every text-bearing hint.
    timeline: timeline && {
      ...timeline, tips: [], prompts: timeline.prompts.map(([time]) => [time, ""]),
      detail: timeline.detail && {
        ...timeline.detail,
        kinds: timeline.detail.kinds.map(kind => ({ ...kind, state: null, tips: [] })),
        agents: timeline.detail.agents.map(agent => ({ ...agent, state: null, tips: [] })),
      },
    },
  };
}

export function lastReport({ asOf, closed, stale }: LiveLane, now: number): string {
  if (!stale) return "";
  if (asOf == null) return "Last update unavailable";
  const day = now - asOf < 12 * 3_600_000 ? "" : shortDay(new Date(asOf)) + ", ";
  return (closed ? "agentsDash was closed at " : "As of ") + day + clockTime(asOf, false);
}
/** Another computer tells the name of a step, and keeps what it is about. */
export function explanation({ needsUpdate, origin, state }: LiveLane): string {
  if (needsUpdate) return "Step needs a newer agentsDash";
  const { label, summary } = state;
  return origin?.here === false && !summary && label !== heading(state) ? label : summary;
}
export const updateHint = ({ needsUpdate, origin }: LiveLane) =>
  needsUpdate ? `${origin!.name} has a newer agentsDash. Update the local app to see the step.` : "";

export const laneName = ({ app, project, title }: LiveLane) => title || project || agentName(app);

export type Board = Record<Group, LiveLane[]>;
export type Order = Record<Group, string[]>;
const eachGroup = <T>(of: (group: Group) => T) =>
  Object.fromEntries(GROUP_IDS.map((group) => [group, of(group)])) as Record<Group, T>;

export const boardOf = (lanes: LiveLane[]): Board =>
  eachGroup((group) => lanes.filter(({ state }) => state.group === group));
export const orderOf = (board: Board): Order => eachGroup((group) => board[group].map(laneId));

/** Rows keep their place while the pointer is over them. New sessions join at the end. */
export function keeping(board: Board, order: Order | null): Board {
  if (!order) return board;
  const left = new Map(GROUP_IDS.flatMap((group) => board[group]).map((lane) => [laneId(lane), lane]));
  const kept = eachGroup((group) =>
    order[group].flatMap((id) => {
      const lane = left.get(id);
      left.delete(id);
      return lane ?? [];
    }),
  );
  return eachGroup((group) => [...kept[group], ...board[group].filter((lane) => left.has(laneId(lane)))]);
}

export function matching(board: Board, term: string): Board {
  const wanted = term.toLowerCase();
  return eachGroup((group) =>
    board[group].filter((lane) =>
      [
        laneName(lane),
        lane.origin?.name ?? "",
        lane.project,
        lane.branch,
        lane.app,
        agentName(lane.app),
        lane.model,
        shortModelName(lane.model),
        ...(lane.timeline?.subagents ?? []),
      ].some((text) => text.toLowerCase().includes(wanted)),
    ),
  );
}

/** `says` names the summary of an open row. */
const PHASES: Record<LaneState["phase"], { icon: IconName; tint?: string; says: string }> = {
  model: { icon: "sparkle", says: "Step" },
  tool: { icon: "terminal", says: "Tool" },
  agents: { icon: "arrow.triangle.branch", says: "Agents" },
  background: { icon: "terminal", says: "Job" },
  done: { icon: "text.bubble", tint: "aqua", says: "Reply" },
  stalled: { icon: "exclamationmark.triangle.fill", tint: "danger", says: "Last" },
  limit: { icon: "clock", says: "Reason" },
  error: { icon: "xmark.octagon.fill", tint: "danger", says: "Error" },
  question: { icon: "questionmark.bubble.fill", tint: "gold", says: "Asks" },
  approval: { icon: "hand.raised.fill", tint: "gold", says: "Review" },
};
const FILES = ["Read file", "Write file", "Edit file"];

export const stateIcon = ({ phase, tool }: LaneState): IconName =>
  phase === "tool" && FILES.includes(toolInfo(tool).action ?? "") ? "doc.text" : PHASES[phase].icon;
export const stateTint = ({ phase, retry, slow }: LaneState) =>
  PHASES[phase].tint ?? (slow || retry ? "gold" : "secondary-ink");
export const summaryLabel = ({ phase, retry }: LaneState) =>
  phase === "model" && retry ? "Retry" : PHASES[phase].says;
/** A row names the side first. What runs there comes in the line below. */
export const heading = ({ label, phase }: LaneState) => (phase === "tool" ? WAITS[RUN].title : label);
/** The side that the row waits for. Other states have an icon instead. */
export const waitOf = ({ phase }: LaneState) => (phase === "model" ? ANSWER : phase === "tool" ? RUN : null);

/** The open row already shows the summary beside the prompt, but not the step of another computer. */
export function subtitle(lane: LiveLane, open: boolean, { now, seen, stale }: Clock): string {
  if (stale) return "Seen " + ago(now - seen);
  const text = explanation(lane);
  if (!open || text !== lane.state.summary) return text;
  const { phase, since } = lane.state;
  return (["done", "error", "limit", "background"].includes(phase) ? "Ended " : "Since ") + clockTime(since);
}

export function statusHint(state: LaneState, app: string): string {
  const { group, late, logged, marked, phase, since, summary, tool, usual } = state;
  if (group === "quiet") return marked ? "Marked done" : summary;
  const agent = agentName(app);
  const at = (minutes: number) => clockTime(since + minutes * 60_000, false);
  switch (phase) {
    case "approval":
      return logged ? "Approval in " + agent : `Approval inferred in ${agent} · No ${toolInfo(tool).noun} start logged`;
    case "question":
      return "Answer in " + agent;
    case "done":
      return "Quiet at " + at(45);
    case "background":
      return "Ready at " + at(5);
    case "model":
    case "tool":
    case "stalled": {
      if (!late) return summary;
      const limits = `Slow after ${duration(late[0])} · Stalled after ${duration(late[1])}`;
      if (!usual) return limits;
      const [p50, p95, p99] = usual.map(duration);
      return `50% within ${p50} · 95% within ${p95} · 99% within ${p99}\n${limits}`;
    }
    default:
      return summary;
  }
}

/** The first 62% of a meter is the time that 95% of steps finish in. The rest leads up to stalled. */
export const NOTCH = 0.62;
export function progress({ late, usual }: LaneState, elapsed: number): number | null {
  if (!usual || !late || !usual[1]) return null;
  const p95 = usual[1];
  if (elapsed <= p95) return (NOTCH * Math.max(0, elapsed)) / p95;
  return Math.min(1, NOTCH + ((1 - NOTCH) * (elapsed - p95)) / Math.max(1, late[1] - p95));
}

export const lastPrompt = ({ timeline }: LiveLane, { end, start }: LiveTurn, until = Infinity) =>
  timeline?.prompts.findLast(([time]) => time >= start && time <= Math.min(until, end ?? Infinity));
export const turnWork = ({ failed, tools }: LiveTurn) =>
  tools ? countLabel(tools, "tool call") + (failed ? `, ${number(failed)} failed` : "") : "no tool calls";
export const turnCost = ({ unpriced, usd }: LiveTurn) => (usd > 0 ? "≈ " + dollars(usd) : unpriced ? "Unpriced" : "");

/** One line of an open session: one kind of its time, or one subagent, which shows all of its own. */
export interface Line {
  id: string;
  name: string;
  wait?: number;
  /** Over the time shown. */
  time: number;
  share?: number;
  /** Set for what goes on now. */
  state?: LaneState | null;
  tips: LiveTip[];
  cells: Cell[];
  failures: number[];
  estimated: boolean;
}
export type Cell = NonNullable<LiveLane["timeline"]>["cells"][number];

export function linesOf({ timeline }: LiveLane): Line[] {
  // The report has them once the row is open.
  if (!timeline?.detail) return [];
  const { cells, detail, estimated, failures } = timeline;
  const shares = percentages(detail.kinds.map(({ time }) => time));
  return [
    ...detail.kinds.map((kind, wait) => {
      const { title } = WAITS[wait];
      return { ...kind, id: title, name: title, wait, share: shares[wait], cells, failures, estimated };
    }),
    ...detail.agents.map((agent) => ({
      ...agent,
      id: "agent/" + agent.id,
      name: agent.name || "Subagent",
      estimated,
    })),
  ];
}

/** The heading of the charts. */
export function verdictOf({ verdict }: LiveTimeData, { now }: Clock): { wait?: number; title: string; note: string } {
  if ("you" in verdict) {
    const { sessions, since } = verdict.you;
    return { title: "User input", note: `${countLabel(sessions, "session")}, longest ${brief(now - since)}` };
  }
  if ("answer" in verdict) return { wait: ANSWER, title: WAITS[ANSWER].title, note: "No answer is complete yet" };
  if ("nobody" in verdict) return { title: "Idle", note: "No active turns" };
  const { kinds, usual } = verdict.kinds;
  const names = kinds.map(([wait], i) => (i ? WAITS[wait].title.toLowerCase() : WAITS[wait].title));
  const shares = kinds.map(([, share]) => share + "%").join(" and ");
  return {
    wait: kinds[0]?.[0],
    title: names.join(" and "),
    note: `${shares} of the time${usual === null ? "" : `, usual ${usual}%`}`,
  };
}

/** What is behind a sum, from the most to the fewest words. */
export function details({ changes, programs, spent, thought, writing }: LiveTimeData, wait: number): string[] {
  if (!spent[wait]) return [];
  switch (wait) {
    case 0: {
      if (!thought) return [];
      const step = duration(thought.now) + " a step";
      return thought.above ? [`${step}, ${times(thought.above)} usual`, step] : [step];
    }
    case 1:
      if (writing === "commands") return ["mostly commands", "commands"];
      if (writing === "both") return ["commands and replies", "half commands"];
      return writing ? ["mostly replies"] : [];
    case 2:
      return [countLabel(changes, "change")];
    default: {
      const longest = programs.map(([name, time]) => name + " " + brief(time));
      return longest.map((_, i) => longest.slice(0, longest.length - i).join(", "));
    }
  }
}
