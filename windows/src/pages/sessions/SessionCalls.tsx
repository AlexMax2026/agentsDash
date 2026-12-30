import type { CSSProperties, ReactNode } from "react";
import { Caption, Glyph, Segments, Tag } from "../../shared/components/Controls";
import { InspectorContent } from "../../shared/components/InspectorContent";
import { InspectorPager } from "../../shared/components/InspectorPager";
import {
  elapsedTime,
  eventDetail,
  eventIcon,
  eventName,
  exactBytes,
  fullName,
  isCall,
  preciseTime,
  sourceLabel,
  turnTitle,
  type Inspector,
} from "../../shared/detail";
import { clockTime, compact, countLabel, number, percent, shortBytes, stamp } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { shortModelName, statusName } from "../../shared/rules";
import { statusTint } from "../../shared/status";
import type { Trace } from "../../shared/trace";
import type { ActivityEvent } from "../../shared/types";

const NOTE = "Logged content only · ↑ toward model · ↓ from model · Status inferred from recent events";

export function SessionCalls({ data, trace }: { data: Inspector; trace: Trace }) {
  const { close, event: chosen, pick, raw, summary } = trace;
  return (
    <div className="session-calls digits">
      <CallBar data={data} trace={trace} />
      <div className="hairline" />
      {summary && (
        <div className="open-call">
          <InspectorContent data={data} pick={pick} />
        </div>
      )}
      <Heads raw={raw} />
      {data.rows.map((id) => {
        const event = data.event(id);
        if (!event) return null;
        const turn = event.kind === "Turn";
        const open = turn ? summary : chosen !== undefined && (raw ? chosen : data.root(chosen)) === event;
        return (
          <div key={id}>
            <button
              className={raw ? "call raw" : "call"}
              data-event={id}
              aria-expanded={open}
              style={{ "--tint": statusTint(event.kind) } as CSSProperties}
              onClick={() => (open ? close() : pick(event))}
            >
              {raw ? <RawCells event={event} /> : <CallCells data={data} event={event} />}
              <Icon name={open ? "chevron.up" : "chevron.down"} size={12} className="secondary" />
            </button>
            {open && !turn && (
              <div className="open-call">
                {!raw && <Chain data={data} top={event} chosen={chosen!} pick={pick} />}
                <InspectorContent data={data} event={chosen} pick={pick} />
              </div>
            )}
          </div>
        );
      })}
      <div className="call-foot">
        <span className="hint cut" title={NOTE}>{NOTE}</span>
        <InspectorPager trace={trace} />
      </div>
    </div>
  );
}

function CallBar({ data, trace }: { data: Inspector; trace: Trace }) {
  const { close, pick, raw, scoped, setTab, showAll, summary, turnTo } = trace;
  const { failures, newer, older, partial, terminal } = data;
  const { responses, tokens, tools } = data.stats!;
  const failed = failures ? countLabel(failures, "failed call") : "";
  const concise = [responses + " model", tools + " tool", tokens !== null && compact(tokens, 4) + " tokens"].filter(Boolean).join(" · ");
  const totals = [
    countLabel(responses, "model call"),
    countLabel(tools, "tool call"),
    tokens !== null && compact(tokens, 4) + " tokens",
    terminal?.duration != null && elapsedTime(terminal.duration),
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <div className="call-bar">
      <Caption icon="point.3.connected.trianglepath.dotted" title="Calls" />
      <div className="turns">
        <Glyph name="chevron.left" label="Older turn" disabled={older == null} onClick={() => turnTo(older!)} />
        <button
          className="aqua"
          title={summary ? "Hide turn details" : "Show turn details"}
          aria-expanded={summary}
          onClick={() => (summary ? close() : pick(null))}
        >
          {turnTitle(data)}
        </button>
        <Glyph name="chevron.right" label="Newer turn" disabled={newer == null} onClick={() => turnTo(newer!)} />
      </div>
      {partial ? (
        <Tag tint="var(--gold)" title="Part of this turn is outside the selected range">Partial</Tag>
      ) : (
        terminal && <Tag tint={statusTint(terminal.label)}>{statusName(terminal.label)}</Tag>
      )}
      {/* The failures come first, so a narrow window cannot cut them off. */}
      <span className="totals hint" title={failed ? failed + " · " + totals : totals}>
        {failed && <span className="danger">{failed}</span>}
        <span className="cut">
          <span className="verbose">{totals}</span>
          <span className="concise">{concise}</span>
        </span>
      </span>
      <span className="spacer" />
      {scoped && (
        <button className="all aqua" title="List calls outside the selected range and filters" onClick={showAll}>
          Show all
        </button>
      )}
      <Segments
        label="View"
        items={["Call tree", "Raw events"]}
        value={raw ? "Raw events" : "Call tree"}
        onChange={setTab}
      />
    </div>
  );
}

function Heads({ raw }: { raw: boolean }) {
  if (raw) {
    return (
      <div className="call raw heads hint">
        {["Event", "Detail", "Time", "Direction", "Size"].map((name) => <span key={name}>{name}</span>)}
      </div>
    );
  }
  return (
    <div className="call heads hint">
      <span>Model call</span>
      <span>Activity</span>
      <span>Time</span>
      <span>Tokens</span>
      <span className="cached" title="Share of input tokens read from the prompt cache">Cached</span>
      <span title="Logged content linked to the model call">Sent / Received</span>
    </div>
  );
}

const Name = ({ event, children }: { event: ActivityEvent; children: ReactNode }) => (
  <span className="line">
    <Icon name={eventIcon(event)} size={15} className="tinted" />
    {children}
  </span>
);

function RawCells({ event }: { event: ActivityEvent }) {
  const { bytes, incoming, kind, label, time } = event;
  return (
    <>
      <Name event={event}><b className="cut">{kind === "Source" ? eventName(event) : kind}</b></Name>
      <span className="cut secondary" title={label}>{sourceLabel(event)}</span>
      <span title={stamp(time)}>{preciseTime(time)}</span>
      <span className="secondary">{bytes == null ? "—" : incoming ? "↓ Received" : "↑ Sent"}</span>
      <span>{bytes == null ? "—" : exactBytes(bytes)}</span>
    </>
  );
}

function CallCells({ data, event }: { data: Inspector; event: ActivityEvent }) {
  const { effort, kind, model, time, usage: { input, output, read } } = event;
  const { received, sent } = data.node(event);
  const usage = kind === "Usage";
  const detail = eventDetail(event);
  return (
    <>
      <Name event={event}>
        <span className="stack">
          <b className="cut">{eventName(event)}</b>
          <span className="hint cut" title={usage ? model || "Unknown" : detail}>
            {usage ? shortModelName(model) + (effort && " · " + effort) : detail}
          </span>
        </span>
      </Name>
      <Activity data={data} event={event} />
      <span className="secondary" title={stamp(time)}>{clockTime(time)}</span>
      {usage ? (
        <span className="stack" title={`${number(input)} in · ${number(output)} out`}>
          <Measure name="In" value={compact(input, 4)} />
          <Measure name="Out" value={compact(output, 4)} />
        </span>
      ) : (
        <span className="secondary">—</span>
      )}
      <span className="cached">{read != null && input && read <= input ? percent(read / input, 1) : "—"}</span>
      {sent !== null && received !== null ? (
        <span className="stack data" title={`${exactBytes(sent)} sent · ${exactBytes(received)} received`}>
          <Measure name="↑" value={shortBytes(sent)} />
          <Measure name="↓" value={shortBytes(received)} />
        </span>
      ) : (
        <span className="secondary">—</span>
      )}
    </>
  );
}

const Measure = ({ name, value }: { name: string; value: string }) => (
  <span className="measure">
    <span className="secondary">{name}</span>
    {value}
  </span>
);

/** Two lines fit, so when more exist a failure or a tool leads. */
function Activity({ data, event }: { data: Inspector; event: ActivityEvent }) {
  const steps = data.children(event).filter(({ kind }) => !["Request", "Context"].includes(kind));
  if (!steps.length) return <span className="secondary">{event.kind === "Usage" ? "No linked activity" : "—"}</span>;
  const failed = (step: ActivityEvent) => data.node(step).failed;
  if (steps.length <= 2) {
    return <span className="stack">{steps.map((step) => <Step key={step.id} data={data} event={step} />)}</span>;
  }
  const lead = steps.find(failed) ?? steps.find(isCall) ?? steps[0];
  const rest = steps.filter((step) => step !== lead);
  const failures = rest.filter(failed).length;
  return (
    <span className="stack">
      <Step data={data} event={lead} />
      <span className="rest" title={rest.map(fullName).join("\n")}>
        <span className="secondary">+{rest.length} more</span>
        {failures > 0 && <span className="danger">{failures} failed</span>}
      </span>
    </span>
  );
}

function Step({ data, event }: { data: Inspector; event: ActivityEvent }) {
  const { elapsed, failed } = data.node(event);
  const took = elapsed ?? event.duration;
  return (
    <span className="step" title={fullName(event)}>
      <Icon name={eventIcon(event)} size={15} style={{ color: failed ? "var(--danger)" : statusTint(event.kind) }} />
      <span className="cut">{eventName(event)}</span>
      {failed && <span className="danger">failed</span>}
      <span className="secondary">{took != null ? elapsedTime(took) : event.bytes != null && shortBytes(event.bytes)}</span>
    </span>
  );
}

function Chain({ data, top, chosen, pick }: {
  data: Inspector;
  top: ActivityEvent;
  chosen: ActivityEvent;
  pick: Trace["pick"];
}) {
  const link = (event: ActivityEvent, depth: number) => {
    const { bytes, duration, id, kind, time, usage } = event;
    const { elapsed, failed } = data.node(event);
    const took = elapsed ?? duration;
    const measure =
      kind === "Usage"
        ? compact(usage.total, 4) + " tokens"
        : took != null
          ? elapsedTime(took)
          : bytes != null
            ? shortBytes(bytes)
            : clockTime(time);
    return (
      <button
        key={id}
        className="event-link"
        aria-pressed={event === chosen}
        title={fullName(event)}
        style={{ "--tint": failed ? "var(--danger)" : statusTint(kind), paddingLeft: 19 + 16 * depth } as CSSProperties}
        onClick={() => pick(event)}
      >
        <Icon name={eventIcon(event)} size={15} className="tinted" />
        <span className="cut" style={{ fontWeight: depth ? 400 : 600 }}>{eventName(event)}</span>
        <span className="spacer" />
        <span className="secondary">{measure}</span>
      </button>
    );
  };
  return (
    <div className="chain">
      {link(top, 0)}
      {data.children(top).map((child) => [link(child, 1), ...data.children(child).map((below) => link(below, 2))])}
    </div>
  );
}
