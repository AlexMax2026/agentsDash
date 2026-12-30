import { useEffect, useState, type ReactNode } from "react";
import { dispatch, flowsOf } from "../bridge";
import {
  elapsedTime,
  eventDetail,
  eventIcon,
  eventName,
  exactBytes,
  isCall,
  preciseTime,
  seconds,
  turnTitle,
  type Inspector,
} from "../detail";
import { number, outputNote, shortBytes, stamp } from "../format";
import { Icon } from "../icons";
import { agentName, statusName } from "../rules";
import { useApp } from "../state";
import { statusTint } from "../status";
import type { Trace } from "../trace";
import type { ActivityEvent, EventId, Flow } from "../types";
import { Blank, FirstRead } from "./Blank";
import { Caption, Tag } from "./Controls";
import { FlowDetail } from "./FlowDetail";
import { ContentMix, UsageMix } from "./MixRing";
import { PayloadReader } from "./PayloadReader";
import { TokenBreakdown } from "./TokenBreakdown";

type Pick = (event: ActivityEvent) => void;

export function InspectorContent({ data, event, pick }: { data: Inspector; event?: ActivityEvent; pick: Pick }) {
  return (
    <div className="inspector digits">
      {event && event.kind !== "Turn" ? (
        <EventContent key={JSON.stringify([event.id, event.origin?.id, data.localId(event)])} data={data} event={event} pick={pick} />
      ) : (
        <TurnContent data={data} />
      )}
    </div>
  );
}

export function NoCalls({ trace: { data, issue, showAll } }: { trace: Trace }) {
  if (!data && !issue) return <FirstRead>Reading the calls…</FirstRead>;
  return (
    <div className="no-calls">
      <Blank
        icon="waveform.path.ecg"
        title="No matching events"
        reason="The selection may be outside this range or the index has changed."
      />
      <button className="command" onClick={showAll}>Show all</button>
    </div>
  );
}

function EventContent({ data, event, pick }: { data: Inspector; event: ActivityEvent; pick: Pick }) {
  const { kind, time } = event;
  const local = data.localId(event);
  const [reading, setReading] = useState(false);
  const readable = isCall(event) || ["Prompt", "Reply", "Execution", "Tool result"].includes(kind);
  return (
    <>
      <div className="head">
        <span className="label" style={{ color: statusTint(kind) }}>
          <Icon name={eventIcon(event)} size={15} />
          <strong className="cut">{eventName(event)}</strong>
        </span>
        <span className="spacer" />
        <span className="hint" title={stamp(time)}>{preciseTime(time)}</span>
      </div>
      {kind === "Usage" ? (
        <CallContent data={data} event={event} pick={pick} />
      ) : (
        <>
          <ActivityContent data={data} event={event} pick={pick} />
          {local != null && readable && <LocalText id={local} />}
          {local != null && kind !== "Source" && (
            <button className="command" onClick={() => setReading(true)}>Check saved body</button>
          )}
          {reading && local != null && <PayloadReader id={local} side="Event" close={() => setReading(false)} />}
        </>
      )}
      {local == null && (
        <span className="hint">
          {event.origin && !event.origin.here ? `Open on ${event.origin.name} to read the original text and the saved body.`
            : "The original text and saved body are unavailable locally."}
        </span>
      )}
      <Record event={event} />
    </>
  );
}

function CallContent({ data, event, pick }: { data: Inspector; event: ActivityEvent; pick: Pick }) {
  const { effort, evidence, fingerprint, observed, provider, requested, returned, usage, version } = event;
  const id = data.localId(event);
  const node = data.node(event);
  const chosen = observed || requested;
  const [flow, setFlow] = useState<Flow | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (id == null) return;
    let active = true;
    flowsOf(id)
      .then(({ records }) => {
        if (active) setFlow(records[0] ?? null);
      })
      .catch(() => {
        // The gateway is optional, and most calls never went through it.
      });
    return () => {
      active = false;
    };
  }, [id]);

  return (
    <>
      <TokenBreakdown usage={usage} parts={node} measured={event.reported_total} />
      <Section
        title="Model"
        label="sources"
        more={
          <div className="more-info">
            <Field name="Requested" value={requested} />
            <Field name="Agent report" value={observed} />
            <Field name="Source" value={evidence} />
            <Field name="Fingerprint" value={fingerprint} />
            <Field name="Provider" value={provider} />
            <Field name="Agent version" value={version} />
          </div>
        }
      >
        <Field name="Agent selected" value={chosen && effort ? `${chosen}   ·   ${effort}` : chosen} />
        <Field name="Server returned" value={returned} />
      </Section>
      <Section
        title="Linked content"
        label="events"
        more={
          <>
            {data.branch(event).map((item) => (
              <Jump key={item.id} event={item} note={sizeOf(item)} pick={pick} />
            ))}
            <span className="hint">Sizes measure logged content. Tool results count as input to the model.</span>
          </>
        }
      >
        {node.sent !== null && node.received !== null ? (
          <div className="content-mix">
            <ContentMix mix={node.mix} sent={node.sent} received={node.received}>
              <Tag
                tint={node.inferred ? "var(--gold)" : "var(--aqua)"}
                title="Logged content for the selected filters. Excludes protocol and network overhead."
              >
                {node.inferred ? "Inferred" : "Matched"}
              </Tag>
            </ContentMix>
          </div>
        ) : (
          <span className="hint">No matching content sizes recorded.</span>
        )}
      </Section>
      {flow && (
        <button className="command" onClick={() => setOpen(true)}>
          Gateway · {shortBytes(flow.sent + flow.received)}
        </button>
      )}
      {flow && open && <FlowDetail flow={flow} close={() => setOpen(false)} />}
    </>
  );
}

function sizeOf(event: ActivityEvent): string {
  const { bytes, counted, duration, time } = event;
  if (bytes != null) return counted === false ? "Filtered" : exactBytes(bytes);
  return duration != null ? seconds(duration) : preciseTime(time);
}

function ActivityContent({ data, event, pick }: { data: Inspector; event: ActivityEvent; pick: Pick }) {
  const { app, blocks, bytes, call, counter, duration, evidence, exit, incoming, kind, label, link, model } = event;
  const { elapsed } = data.node(event);
  const parent = data.event(event.parent_id);
  const root = data.root(event);
  const children = data.children(event);
  const result = children.find((child) => child.kind === "Tool result");
  return (
    <>
      {kind === "Source" && (
        <>
          <Field name="Source line" value={event.source_line} />
          {counter != null && <Field name="Last usage" value={number(counter) + " tokens"} />}
          <span className="hint">
            {counter != null
              ? "This counter is excluded from totals. Response records already supply usage for this turn."
              : "Source metadata only. This line has no separate indexed event."}
          </span>
        </>
      )}
      {elapsed != null ? (
        <Score value={seconds(elapsed)} unit="to result" />
      ) : duration != null ? (
        <Score value={seconds(duration)} unit="duration" />
      ) : (
        bytes != null && <Score value={number(bytes)} unit="bytes" />
      )}
      {isCall(event) ? (
        <>
          <Field name="Tool" value={label} />
          <Field name="Call ID" value={call} />
          {bytes != null && <Field name="Input" value={exactBytes(bytes)} />}
          {result ? (
            <>
              <Field name="Result logged" value={preciseTime(result.time)} />
              {result.bytes != null && <Field name="Result size" value={exactBytes(result.bytes)} />}
            </>
          ) : (
            <Field name="Result" value="No unique match in this range" />
          )}
        </>
      ) : kind === "Execution" ? (
        <>
          <Field name="Status" value={eventDetail(event)} />
          {exit != null && <Field name="Exit code" value={exit} tint={exit ? "danger" : "aqua"} />}
          {event.started_at_ms != null && <Field name="Started" value={preciseTime(event.started_at_ms)} />}
          <Field name="Execution ID" value={call} />
          <Field name="Association" value={parent ? link : "No unique match"} />
        </>
      ) : (
        kind !== "Source" && (
          <>
            <Field name="Event" value={eventDetail(event)} />
            {call && <Field name={kind === "Subagent" ? "Subagent ID" : "Call ID"} value={call} />}
            {bytes != null && <Field name="Direction" value={incoming ? "Received from model" : "Sent to model"} />}
            {blocks?.map((size, i) => <Field key={i} name={`Text block ${i + 1}`} value={exactBytes(size)} />)}
          </>
        )
      )}
      {kind === "Approval" && (
        <span className="hint">
          Review the permission request in {agentName(app)} using this session ID. Gateway approvals are separate.
        </span>
      )}
      {kind === "Decision" && (
        <span className="hint">
          Claude Code logs the permission outcome when the tool resolves. Pending calls may still appear to be running.
        </span>
      )}
      {(parent || children.length > 0) && (
        <Section title="Call chain">
          {parent && root.id !== parent.id && <Jump event={root} note={parent.link} pick={pick} />}
          {parent && <Jump event={parent} note={link} pick={pick} />}
          {children.map((child) => <Jump key={child.id} event={child} note={child.link} pick={pick} />)}
        </Section>
      )}
      {evidence && <Field name="Evidence" value={evidence} />}
      {model && <Field name="Model label" value={model} />}
    </>
  );
}

function TurnContent({ data }: { data: Inspector }) {
  const { breakdown, executions, failures, incomplete, partial, reasoning, terminal, turn } = data;
  const stats = data.stats!;
  const { cached, input, output, tokens, written } = stats;
  return (
    <>
      <div className="head">
        <Caption icon="arrow.triangle.branch" title={turnTitle(data)} />
        <span className="spacer" />
        {terminal && <Tag tint={statusTint(terminal.label)}>{statusName(terminal.label)}</Tag>}
      </div>
      {partial && (
        <span className="hint">Totals cover the selected interval. Show all to include the rest of the turn.</span>
      )}
      {incomplete || stats.missing > 0 ? (
        <>
          <Score value={number(tokens)} unit="tokens recorded" />
          <Field name="Input / output" value={`${number(input)} / ${number(output)}`} />
          <span className="hint">Some usage fields are missing. Only available values are summed.</span>
        </>
      ) : (
        stats.responses > 0 &&
        breakdown && (
          <>
            <TokenBreakdown usage={{ total: tokens, input, output, read: cached, write: written, reasoning }} parts={breakdown} />
            {outputNote(stats) && <span className="hint">{outputNote(stats)}</span>}
          </>
        )
      )}
      {terminal && (
        <Section title="Turn timing">
          {terminal.started_at_ms != null && <Field name="Started" value={preciseTime(terminal.started_at_ms)} />}
          <Field name="Ended" value={preciseTime(terminal.time)} />
          <Field name="Duration" value={terminal.duration != null && elapsedTime(terminal.duration)} />
          <Field name="First token" value={terminal.first_token_ms != null && seconds(terminal.first_token_ms)} />
        </Section>
      )}
      <Section title="Activity">
        <Field name="Model calls" value={number(stats.responses)} />
        <Field name="Tool calls" value={number(stats.tools)} />
        <Field name="Executions" value={number(executions)} />
        <Field name="Failed calls" value={number(failures)} tint={failures ? "danger" : undefined} />
      </Section>
      {stats.bytes !== null && (
        <>
          <div className="hairline" />
          <div className="content-mix">
            <UsageMix stats={stats}><strong>Content</strong></UsageMix>
          </div>
        </>
      )}
      {terminal ? <Record event={terminal} /> : turn && <Field name="Turn ID" value={turn} />}
    </>
  );
}

/** The text of a message or a call, which the index does not keep. */
function LocalText({ id }: { id: EventId }) {
  const [text, setText] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!open) return;
    let active = true;
    dispatch<{ text: string; truncated: boolean }>(["inspect", String(id)])
      .then((found) => found.text + (found.truncated ? "\n…" : ""), (error) => (error instanceof Error ? error.message : String(error)))
      .then((found) => {
        if (active) setText(found);
      });
    return () => {
      active = false;
      setText(null);
    };
  }, [id, open]);
  return (
    <>
      <div className="hairline" />
      <button className="command" aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? "Hide text" : "Read local text"}
      </button>
      {open ? (
        <pre>{text ?? "Reading…"}</pre>
      ) : (
        <span className="hint">
          Reads up to 2,000 characters on demand. Text may be sensitive. Preview line breaks between blocks are excluded from
          byte counts.
        </span>
      )}
    </>
  );
}

function Record({ event }: { event: ActivityEvent }) {
  const { view: { eventFields } } = useApp();
  const [open, setOpen] = useState(eventFields === "JSON");
  const [raw, setRaw] = useState(eventFields === "JSON");
  const { kind, response_id: response, root_turn: root, source_line: line, turn } = event;
  const [name, value] =
    kind === "Usage"
      ? ["Response ID", response || "Not recorded"]
      : kind === "Turn"
        ? ["Turn ID", turn]
        : ["Source record", line != null ? "Line " + line : kind];
  return (
    <>
      <div className="hairline" />
      <button className="record" aria-expanded={open} onClick={() => setOpen(!open)}>
        {name}
        <code className="cut">{value}</code>
        <Icon name={open ? "chevron.up" : "chevron.down"} size={12} />
      </button>
      {open && (
        <>
          {event.origin && <Field name="Computer" value={event.origin.name} />}
          <Field name="Record type" value={event.source_type} />
          <Field name="Source line" value={line} />
          <Field name="Session ID" value={event.thread} />
          <Field name="Turn ID" value={turn} />
          {root && root !== turn && <Field name="Root turn" value={root} />}
          {event.parent && <Field name="Parent session" value={event.parent} />}
          {event.source_session && <Field name="Source session" value={event.source_session} />}
          {(kind === "Usage" || response) && <Field name="Response ID" value={response} />}
          {event.linked_response && <Field name="Linked response" value={event.linked_response} />}
          <Field name={event.app === "Codex" ? "HTTP request ID" : "Request reference"} value={event.request} />
          <button className="command" aria-expanded={raw} onClick={() => setRaw(!raw)}>
            {raw ? "Hide" : "Show"} developer metadata
          </button>
          {raw && <pre>{JSON.stringify(event, sorted, 2)}</pre>}
        </>
      )}
    </>
  );
}

const sorted = (_key: string, value: unknown) =>
  value && typeof value === "object" && !Array.isArray(value) ? Object.fromEntries(Object.entries(value).sort()) : value;

function Field({ name, value, tint }: { name: string; value: string | number | false | null | undefined; tint?: string }) {
  const known = value === 0 || Boolean(value);
  return (
    <div className="field">
      <span className="secondary">{name}</span>
      <span className={known ? `selectable ${tint ?? ""}` : "secondary"}>{known ? value : "Not recorded"}</span>
    </div>
  );
}

function Section({ title, label, more, children }: { title: string; label?: string; more?: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <div className="section">
        <strong>{title}</strong>
        {more && (
          <button className="toggle aqua" aria-expanded={open} onClick={() => setOpen(!open)}>
            {open ? "Hide" : "Show"} {label}
            <Icon name={open ? "chevron.up" : "chevron.down"} size={11} />
          </button>
        )}
      </div>
      {children}
      {open && more}
    </>
  );
}

const Score = ({ value, unit }: { value: string; unit: string }) => (
  <div className="score">
    <b className="selectable">{value}</b>
    <span className="secondary">{unit}</span>
  </div>
);

function Jump({ event, note, pick }: { event: ActivityEvent; note?: string | null; pick: Pick }) {
  return (
    <button className="event-link" onClick={() => pick(event)}>
      <Icon name={eventIcon(event)} size={15} style={{ color: statusTint(event.kind) }} />
      <span className="cut">{eventName(event)}</span>
      <span className="spacer" />
      <span className={event.link?.startsWith("Inferred") ? "gold" : "secondary"}>{note}</span>
      <Icon name="chevron.right" size={11} className="secondary" />
    </button>
  );
}
