import type { MouseEvent } from "react";
import { AgentLogo } from "../../shared/components/AgentLogo";
import { ago, compact, countLabel, duration, number, stamp, timer } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { agentName } from "../../shared/rules";
import type { LiveLane } from "../../shared/types";
import type { BoardLayout, TimeAxis } from "./axis";
import { LaneTrack } from "./LaneTrack";
import type { MonitorField } from "../../shared/monitorOrder";
import { place } from "./order";
import { laneMarks } from "./marks";
import { TrackSwatch } from "./TrackLegend";
import { usageText, usedBy, type LiveUsage } from "./usage";
import { explanation, heading, laneId, laneName, lastReport, NOTCH, progress, stateIcon, stateTint, statusHint, subtitle, updateHint, waitOf } from "./words";

function Meter({ share, gold = false, notch = false, title }: { share: number; gold?: boolean; notch?: boolean; title?: string }) {
  return (
    <div className="meter" title={title}>
      <i style={{ width: `${100 * Math.min(1, Math.max(0, share))}%`, background: `var(--${gold ? "gold" : "secondary-ink"})` }} />
      {notch && <i className="notch" style={{ left: `${100 * NOTCH}%` }} />}
    </div>
  );
}

export function LaneRow({ lane, axis, layout, usage, sort, open, onToggle, onDone, onMenu }: {
  lane: LiveLane;
  axis: TimeAxis;
  layout: BoardLayout;
  usage: LiveUsage;
  sort: MonitorField;
  open: boolean;
  onToggle: () => void;
  onDone: () => void;
  onMenu: (event: MouseEvent) => void;
}) {
  const { app, state } = lane;
  const { now, seen, stale } = axis.clock;
  const quiet = state.group === "quiet";
  const muted = quiet || stale;
  const name = laneName(lane);
  const location = [lane.origin?.name, place(lane, sort, now)].filter(Boolean).join(" · ");
  const asOf = lastReport(lane, now);
  const elapsed = (stale ? seen : now) - state.since;
  const finished = (state.phase === "done" ? "Finished " : state.label + " · ") + ago(now - state.since);
  const spoken = quiet ? finished : `${heading(state)}, ${duration(elapsed)}. ${explanation(lane)}`;
  return (
    <div
      className={`lane cols ${state.group}${open ? " open" : ""}`}
      style={{ ["--tint" as string]: `var(--${muted ? "secondary-ink" : stateTint(state)})` }}
      role="button"
      tabIndex={0}
      aria-expanded={open}
      aria-label={`${name}, ${agentName(app)}. ${asOf || spoken}`}
      data-lane={laneId(lane)}
      onClick={onToggle}
      onContextMenu={onMenu}
    >
      <div className="lane-name" title={`${name}\n${agentName(app)} · ${lane.model || "Unknown"}\nSession ID: ${lane.thread}`}>
        <div className="lane-text">
          <b className="cut">{name}</b>
          <div className="hint">
            <AgentLogo app={app} size={14} />
            <span className="cut" title={location}>{location}</span>
            {lane.running > 0 && (
              <b className="subagents" title={countLabel(lane.running, "subagent")}>
                <Icon name="arrow.triangle.branch" size={11} />{lane.running}
              </b>
            )}
          </div>
        </div>
      </div>
      <LaneTrack axis={axis} marks={laneMarks(lane, axis, layout.lane)} line="" />
      {asOf ? (
        <span className="as-of gold" title={stamp(lane.asOf)}>{asOf}</span>
      ) : quiet ? (
        <span className="cut hint" title={statusHint(state, app)}>{finished}</span>
      ) : (
        <Status lane={lane} axis={axis} elapsed={elapsed} open={open} onDone={onDone} />
      )}
      <Context lane={lane} muted={muted} />
      <Used lane={lane} usage={usage} now={now} muted={muted} />
    </div>
  );
}

function Status({ lane, axis: { clock }, elapsed, open, onDone }: {
  lane: LiveLane;
  axis: TimeAxis;
  elapsed: number;
  open: boolean;
  onDone: () => void;
}) {
  const { app, state } = lane;
  const { stale } = clock;
  const { group, phase, retry, slow, usual } = state;
  const working = group === "working";
  const calm = working && !slow && !retry;
  const wait = waitOf(state);
  // Nothing more happens on its own, so the user can mark it done.
  const stopped = group === "yours" || ["error", "stalled", "limit"].includes(phase);
  const share = progress(state, elapsed);
  return (
    <div className="lane-text">
      <div className={calm && !stale ? "status calm" : "status"} title={statusHint(state, app)}>
        <span className="mark">
          {calm && !stale && wait !== null ? <TrackSwatch mark={wait} /> : <Icon name={stateIcon(state)} size={13} weight={1.5} />}
        </span>
        <b className="cut">{heading(state)}</b>
        <span className="spacer" />
        {/* Steps under five seconds pass too fast to time. */}
        {!stale && phase !== "limit" && (!working || elapsed >= 5000) && <b className="digits">{timer(elapsed)}</b>}
      </div>
      <div className="summary-line">
        <span className="cut hint" title={updateHint(lane) || explanation(lane)}>{subtitle(lane, open, clock)}</span>
        <span className="spacer" />
        {!stale && stopped && (
          <button
            className="pill done"
            title="Move to Quiet until its next step"
            onClick={(event) => {
              event.stopPropagation();
              onDone();
            }}
          >
            Done
          </button>
        )}
        {!stale && !stopped && working && share !== null && (
          <Meter
            share={elapsed >= 5000 ? share : 0}
            gold={slow}
            notch
            title={`95% finish within ${duration(usual![1])}. The notch marks that time.`}
          />
        )}
      </div>
    </div>
  );
}

function Context({ lane: { app, compaction, context }, muted }: { lane: LiveLane; muted: boolean }) {
  if (!context) {
    return <span className="amount hint" title={agentName(app) + " does not log the context size"}>—</span>;
  }
  const share = compaction ? context / compaction : null;
  const full = !muted && share !== null && share >= 0.85;
  return (
    <div
      className={`amount digits ${full ? "gold" : muted ? "secondary" : ""}`}
      title={
        number(context) + " tokens. " +
        (compaction ? `Sessions with this model were compacted near ${compact(compaction)}.` : "No compaction of this model on record.")
      }
    >
      {compact(context)}
      {share !== null && <Meter share={share} gold={full} />}
    </div>
  );
}

function Used({ lane, usage, now, muted }: { lane: LiveLane; usage: LiveUsage; now: number; muted: boolean }) {
  const total = usedBy(lane, usage);
  const { tokens = 0, unpriced = 0 } = lane.timeline ?? {};
  const title = !lane.timeline && lane.origin?.here === false ? "Session totals are not available yet." :
    `${number(tokens)} tokens since it started ${ago(now - lane.first)}, subagents included.` +
    (usage.priced && unpriced ? ` Without a list price: ${countLabel(unpriced, "model call")}.` : "");
  if (!total) return <span className="amount hint" title={title}>{!lane.timeline ? "—" : total == null ? "Unpriced" : "0"}</span>;
  return (
    <div
      className={muted ? "amount digits secondary" : "amount digits"}
      title={title + " The bar compares it with the largest session listed."}
    >
      {usageText(usage, total)}
      <Meter share={total / Math.max(total, usage.largest)} />
    </div>
  );
}
