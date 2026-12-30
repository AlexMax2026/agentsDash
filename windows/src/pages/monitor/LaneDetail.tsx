import type { ReactNode } from "react";
import { clockTime, compact, countLabel, duration, number } from "../../shared/format";
import { Icon } from "../../shared/icons";
import type { LiveLane, LiveTurn } from "../../shared/types";
import type { TimeAxis } from "./axis";
import { LaneTrack } from "./LaneTrack";
import { marksOf } from "./marks";
import { SplitBar } from "./SplitBar";
import { TrackSwatch } from "./TrackLegend";
import { heading, laneId, lastPrompt, linesOf, summaryLabel, turnCost, WAITS, waitLength, type Line } from "./words";

const HEIGHT = 22;

export function LaneDetail({ lane, axis, onOpenSessions }: { lane: LiveLane; axis: TimeAxis; onOpenSessions: () => void }) {
  const hidden = lane.timeline?.detail?.hidden ?? 0;
  return (
    <div className="lane-detail cols" data-lane={laneId(lane)}>
      <div className="lane-lines">
        {linesOf(lane).map((line) => (
          <div key={line.id} className="cols">
            <LineName line={line} />
            <LaneTrack axis={axis} marks={marksOf(line, axis, HEIGHT)} line={line.id} />
          </div>
        ))}
        {hidden > 0 && <div className="hint more">{countLabel(hidden, "more subagent")}</div>}
      </div>
      <TurnSummary lane={lane} axis={axis} onOpenSessions={onOpenSessions} />
    </div>
  );
}

function LineName({ line: { estimated, name, share, state, time, wait } }: { line: Line }) {
  const note = wait === undefined ? `${name}. ${state ? `${heading(state)}, ${state.summary}` : "Finished"}` : WAITS[wait].note;
  return (
    <div className="line-name" title={note}>
      {wait === undefined ? <Icon name="arrow.triangle.branch" size={11} className="secondary" /> : <TrackSwatch mark={wait} />}
      <span className="cut">{name}</span>
      <span className="spacer" />
      <span className="secondary digits">
        {wait === undefined ? duration(time) : `${waitLength(wait, time, estimated)} · ${share}%`}
      </span>
    </div>
  );
}

function TurnSummary({ lane, axis, onOpenSessions }: { lane: LiveLane; axis: TimeAxis; onOpenSessions: () => void }) {
  const { state, timeline } = lane;
  const turn = timeline?.turns.at(-1);
  const prompt = turn && lastPrompt(lane, turn);
  const input = prompt ? prompt[1] || clockTime(prompt[0]) : "—";
  return (
    <div className="turn">
      {lane.origin?.here === false && (lane.wordsHidden || !state.summary)
        ? <span className="hint">The words are on {lane.origin.name}.</span>
        : <>
          {timeline && <Field name="User"><span className="cut" title={input}>{input}</span></Field>}
          <Field name={summaryLabel(state)}><b className="lines" title={state.summary}>{state.summary}</b></Field>
        </>}
      {turn && <Field name="Turn"><TurnUsage turn={turn} axis={axis} /></Field>}
      <div className="turn-foot">
        {turn && (
          <span className="secondary digits">
            {number(turn.responses)} model · {countLabel(turn.tools, "tool call")}
            {turn.failed > 0 && <> · <b className="danger">{number(turn.failed)} failed</b></>}
          </span>
        )}
        <span className="spacer" />
        <button className="aqua" aria-label="Open in Sessions" onClick={onOpenSessions}>
          Sessions
          <Icon name="arrow.up.right" size={11} />
        </button>
      </div>
    </div>
  );
}

const Field = ({ name, children }: { name: string; children: ReactNode }) => (
  <div className="turn-field">
    <span className="secondary">{name}</span>
    {children}
  </div>
);

function TurnUsage({ turn, axis: { clock } }: { turn: LiveTurn; axis: TimeAxis }) {
  const end = turn.end ?? clock.seen;
  const until = turn.end == null && !clock.stale ? "now" : clockTime(end);
  const note = turn.unpriced
    ? `Subagents included. ${countLabel(turn.unpriced, "model call")} without a list price.`
    : "Subagents included. Dollars are estimated from list prices.";
  return (
    <div className="turn-usage digits" title={`${clockTime(turn.start)} – ${until}\n${note}`}>
      <b>{duration(Math.max(0, end - turn.start))}</b>
      <SplitBar split={turn.split} />
      <span>{compact(turn.tokens)} tokens</span>
      {turnCost(turn) && <span className="secondary">{turnCost(turn)}</span>}
    </div>
  );
}
