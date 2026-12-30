import { useEffect, useState, type ReactNode } from "react";
import { getCli, hostSend, hub } from "../bridge";
import { shortBytes } from "../format";
import { Icon } from "../icons";
import { AGENT_ORDER, agentName } from "../rules";
import { useApp, useAutostart } from "../state";
import type { HubConfig, HubState, Policy, Review } from "../types";
import { CollectorBadge, CollectorControl } from "./Collector";
import { Caption, Segments, Tag } from "./Controls";
import { PayloadReader } from "./PayloadReader";
import { ModelName } from "./SeriesMark";
import { Confirm, Sheet } from "./Sheet";

/** What "via" calls each agent, in the order of the gateway's origins. */
const COMMANDS = ["codex", "claude", "agy"];

const FIELDS = [
  "enabled", "port", "dev", "timeout", "days", "limit_mb",
  "rules", "app", "direction", "model", "session", "project", "keyword", "action",
];
const same = (a: HubConfig, b: HubConfig) => JSON.stringify(a, FIELDS) === JSON.stringify(b, FIELDS);

const within = (value: number, least: number, most: number) => Number.isInteger(value) && value >= least && value <= most;
const isValid = ({ port, limit_mb, days, timeout, rules }: HubConfig) =>
  within(port, 1024, 65535) &&
  within(limit_mb, 1, 102400) &&
  within(days, 1, 3650) &&
  within(timeout, 1, 300) &&
  rules.length <= 100 &&
  rules.every(({ keyword }) => new TextEncoder().encode(keyword).length <= 2048);

interface Part {
  config: HubConfig;
  change: (patch: Partial<HubConfig>) => void;
}

export function CapturePanel() {
  const { capturePanel: { open } } = useApp();
  return open ? <CaptureSheet /> : null;
}

function CaptureSheet() {
  const { capturePanel: { tab }, closeCapture, hostFatal, hostState, openCapture, refresh } = useApp();
  const gateway = hostState?.gateway;
  const [stored, setStored] = useState(gateway?.config);
  const [draft, setDraft] = useState(stored);
  if (gateway && !(stored && same(gateway.config, stored))) {
    // Keep edits that are not saved yet.
    if (!draft || !stored || same(draft, stored)) setDraft(gateway.config);
    setStored(gateway.config);
  }
  const [working, setWorking] = useState(false);
  const [issue, setIssue] = useState("");
  const waiting = gateway?.pending.length;

  const update = async (op: "configure" | "decide" | "clear", data: unknown = {}) => {
    setWorking(true);
    try {
      await hostSend(op, data);
      setIssue("");
      refresh();
    } catch {
      setIssue(
        op === "decide" ? "Decision expired or already recorded." : "Cannot update capture. Check the collector and limits.",
      );
    }
    setWorking(false);
  };
  const changed = Boolean(draft && stored && !same(draft, stored));
  const part = draft && { config: draft, change: (patch: Partial<HubConfig>) => setDraft({ ...draft, ...patch }) };
  return (
    <Sheet className="capture" label="Capture & approvals" close={closeCapture}>
      <div className="row">
        <Caption icon="shield.lefthalf.filled" title="Capture & approvals" />
        <span className="spacer" />
        {gateway && (
          <Tag tint={gateway.state === "Listening" ? "var(--aqua)" : "var(--secondary-ink)"}>{gateway.state}</Tag>
        )}
        <button className="command" onClick={closeCapture}>Done</button>
      </div>
      <div className="row">
        <Segments label="Section" items={["Capture", "Rules", "Approvals", "Storage"]} value={tab} onChange={openCapture} />
        <span className="spacer" />
        {waiting ? <button className="gold" onClick={() => openCapture("Approvals")}>{waiting} waiting</button> : null}
      </div>
      <div className="hairline" />
      {gateway && part ? (
        <>
          <div className="scroll" key={tab}>
            {tab === "Capture" && <Gateway {...part} gateway={gateway} />}
            {tab === "Rules" && <Rules {...part} />}
            {tab === "Approvals" && (
              <Approvals
                pending={gateway.pending}
                disabled={working}
                decide={({ id, side }, allow) => void update("decide", { id, side, allow })}
              />
            )}
            {tab === "Storage" && <Storage {...part} clear={() => void update("clear")} fail={setIssue} />}
          </div>
          <div className="hairline" />
          <div className="row">
            {issue ? (
              <span className="danger" role="alert">{issue}</span>
            ) : changed ? (
              <span className="gold">Unsaved changes</span>
            ) : (
              <span className="hint">Policies apply to new gateway requests.</span>
            )}
            <span className="spacer" />
            {working && <span className="spinner" />}
            <button className="command" disabled={working || !changed} onClick={() => setDraft(stored)}>Reset</button>
            <button
              className="command filled"
              disabled={working || !changed}
              onClick={() => {
                if (isValid(part.config)) void update("configure", part.config);
                else setIssue("Check port, retention, timeout and rule size.");
              }}
            >
              Save changes
            </button>
          </div>
        </>
      ) : (
        <span className="scroll">
          {hostFatal ? "Restart agentsDash to change capture settings." : "Reading local settings…"}
        </span>
      )}
      <div className="hairline" />
      <div className="row small">
        <CollectorBadge />
        <span className="spacer" />
        <CollectorControl />
      </div>
    </Sheet>
  );
}

const Switch = ({ on, onChange, children }: { on: boolean; onChange: (on: boolean) => void; children: string }) => (
  <label className="row">
    <input type="checkbox" role="switch" className="switch" checked={on} onChange={() => onChange(!on)} />
    {children}
  </label>
);

const NumberField = ({ label, value, onChange }: { label: string; value: number; onChange: (value: number) => void }) => (
  <input
    type="number"
    aria-label={label}
    value={Number.isNaN(value) ? "" : value}
    onChange={(event) => onChange(event.target.valueAsNumber)}
  />
);

function Gateway({ config, change, gateway }: Part & { gateway: HubState }) {
  const [cli, setCli] = useState<string | null>(null);
  const [copied, setCopied] = useState("");
  useEffect(() => {
    void getCli().then(setCli);
  }, []);
  return (
    <>
      <div className="row">
        <Switch on={config.enabled} onChange={(enabled) => change({ enabled })}>Local API gateway</Switch>
        <span className="spacer" />
        <span className="hint">127.0.0.1</span>
        <NumberField label="Port" value={config.port} onChange={(port) => change({ port })} />
      </div>
      <p className="hint">
        Only clients launched through this gateway can be reviewed. Direct connections remain log-only. HTTP and SSE support up
        to 32 MiB per body.
      </p>
      <div className="hairline" />
      <Switch on={config.dev} onChange={(dev) => change({ dev })}>Dev recording</Switch>
      <p className="hint">
        Save complete routed request and response bodies, plus new prompts, replies and tool data available in local logs. They
        may contain sensitive content. Standard keeps metadata and holds review bodies temporarily.
      </p>
      <div className="hairline" />
      <b>Launch in PowerShell</b>
      {COMMANDS.map((command, i) => (
        <div className="row" key={command}>
          <span className="client">{agentName(AGENT_ORDER[i])}</span>
          <span className="hint cut">{gateway.config.origins[i]}</span>
          <span className="spacer" />
          <button
            className="command"
            disabled={gateway.state !== "Listening" || !cli}
            onClick={() =>
              void navigator.clipboard
                .writeText(`& '${cli!.replaceAll("'", "''")}' via ${command}`)
                .then(() => setCopied(command))
            }
          >
            {copied === command ? "Copied" : "Copy command"}
          </button>
        </div>
      ))}
      <p className="hint">
        Use API credentials. Antigravity requires the Gemini provider. Each command affects one launch. Verify activity in
        Network before relying on rules.
      </p>
    </>
  );
}

function Rules({ config, change }: Part) {
  const { rules, timeout } = config;
  const edit = (index: number, patch: Partial<Policy>) =>
    change({ rules: rules.map((rule, i) => (i === index ? { ...rule, ...patch } : rule)) });
  const wait = (step: 1 | -1, name: string) => (
    <button
      aria-label={name + " timeout"}
      disabled={!within(timeout + step, 1, 300)}
      onClick={() => change({ timeout: timeout + step })}
    >
      <Icon name={step > 0 ? "chevron.up" : "chevron.down"} size={10} />
    </button>
  );
  const text = (index: number, key: "keyword" | "model" | "session" | "project", label: string) => (
    <input
      type="text"
      aria-label={label}
      placeholder={label}
      value={rules[index][key]}
      onChange={(event) => edit(index, { [key]: event.target.value })}
    />
  );
  return (
    <>
      <div className="row digits">
        <button
          className="command"
          disabled={rules.length >= 100}
          onClick={() =>
            change({
              rules: [
                ...rules,
                { app: "", direction: "Up", model: "", session: "", project: "", keyword: "", action: "Ask" },
              ],
            })
          }
        >
          <Icon name="plus" size={12} weight={1.6} />
          Add rule
        </button>
        <span className="spacer" />
        Deny after {timeout}s
        <span className="counter">
          {wait(1, "Increase")}
          {wait(-1, "Decrease")}
        </span>
      </div>
      <p className="hint">
        Up checks requests before sending. Down buffers the response before delivery. Block takes priority over Ask. Empty
        fields match all. Model and session use client-provided IDs available before sending.
      </p>
      {rules.map(({ app, direction, action }, i) => (
        <div className="policy" key={i}>
          <div className="row">
            <span className="secondary digits">#{i + 1}</span>
            <select aria-label="Agent" value={app} onChange={(event) => edit(i, { app: event.target.value })}>
              <option value="">All agents</option>
              {AGENT_ORDER.map((id) => <option key={id} value={id}>{agentName(id)}</option>)}
            </select>
            <Segments
              label="Rule direction"
              items={["Up", "Down", "Both"]}
              value={direction}
              onChange={(next) => edit(i, { direction: next })}
            />
            <span className="spacer" />
            <Segments
              label="Rule action"
              items={["Ask", "Block"]}
              value={action}
              onChange={(next) => edit(i, { action: next })}
            />
            <button
              className="command"
              title="Remove rule"
              aria-label="Remove rule"
              onClick={() => change({ rules: rules.filter((_, at) => at !== i) })}
            >
              <Icon name="trash" size={14} />
            </button>
          </div>
          {text(i, "keyword", "Keyword or tool name · case insensitive")}
          <div className="row">
            {text(i, "model", "Model ID")}
            {text(i, "session", "Session ID")}
            {text(i, "project", "Project")}
          </div>
        </div>
      ))}
      {!rules.length && (
        <span className="label secondary">
          <Icon name="shield.lefthalf.filled" size={15} />
          No active rules
        </span>
      )}
    </>
  );
}

function Approvals({ pending, disabled, decide }: {
  pending: Review[];
  disabled: boolean;
  decide: (review: Review, allow: boolean) => void;
}) {
  const [read, setRead] = useState<Review | null>(null);
  return (
    <>
      {!pending.length && (
        <>
          <span className="label aqua">
            <Icon name="checkmark" size={15} />
            No pending approvals
          </span>
          <p className="hint">New requests also show in the system tray. Unanswered reviews expire and are denied.</p>
        </>
      )}
      {pending.map((review) => (
        <div className="review" key={review.id + review.side}>
          <div className="row">
            <Tag tint={`var(--${review.side === "Up" ? "aqua" : "mauve"})`}>{review.side}</Tag>
            <b>{agentName(review.app)}</b>
            <ModelName id={review.model} />
            <span className="spacer" />
            <span className="hint">Rule {review.rule}{"   ·   "}{review.host}</span>
          </div>
          <div className="row">
            Expires in <Countdown until={review.deadline} />
            <span className="spacer" />
            <button className="command" onClick={() => setRead(review)}>Inspect</button>
            <button className="command danger" disabled={disabled} onClick={() => decide(review, false)}>Deny</button>
            <button className="command filled" disabled={disabled} onClick={() => decide(review, true)}>Allow once</button>
          </div>
        </div>
      ))}
      {read && <PayloadReader id={read.id} side={read.side} close={() => setRead(null)} />}
    </>
  );
}

function Countdown({ until }: { until: number }) {
  const left = () => Math.max(0, Math.ceil((until - Date.now()) / 1000));
  const [seconds, setSeconds] = useState(left);
  useEffect(() => {
    const timer = setInterval(() => setSeconds(left()), 1000);
    return () => clearInterval(timer);
  });
  return <span className="digits">{Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}</span>;
}

function Storage({ config, change, clear, fail }: Part & { clear: () => void; fail: (issue: string) => void }) {
  const { revision } = useApp();
  const [sizes, setSizes] = useState<{ stored: number; indexBytes: number } | null>(null);
  const [asking, setAsking] = useState(false);
  const { on: login, busy, toggle } = useAutostart(fail);
  useEffect(() => {
    let active = true;
    hub<{ stored: number; indexBytes: number }>("status").then(
      (found) => {
        if (active) setSizes(found);
      },
      () => {},
    );
    return () => {
      active = false;
    };
  }, [revision]);
  const line = (name: ReactNode, value: ReactNode) => (
    <div className="row digits">
      {name}
      <span className="spacer" />
      {value}
    </div>
  );
  return (
    <>
      {line(<span className="secondary">Activity index</span>, shortBytes(sizes?.indexBytes))}
      {line(<span className="secondary">Encrypted bodies</span>, shortBytes(sizes?.stored))}
      <div className="hairline" />
      {line(
        "Gateway and Dev retention",
        <>
          <NumberField label="Retention in days" value={config.days} onChange={(days) => change({ days })} />
          <span className="unit">days</span>
        </>,
      )}
      {line(
        "Body storage limit",
        <>
          <NumberField label="Storage limit in MiB" value={config.limit_mb} onChange={(limit_mb) => change({ limit_mb })} />
          <span className="unit">MiB</span>
        </>,
      )}
      <p className="hint">
        Keep 1–3,650 days and 1–102,400 MiB. Oldest bodies expire first. Daily gateway totals stay when records expire. The
        activity index stays available when originals or captures expire. Keys live in the same private user folder.
      </p>
      <button className="command danger" onClick={() => setAsking(true)}>Clear captures…</button>
      <div className="hairline" />
      {line(
        "Monitor from the system tray at login",
        <button
          className="command"
          disabled={busy}
          onClick={toggle}
        >
          {login ? "Disable" : "Enable"}
        </button>,
      )}
      <p className="hint">
        Closing the window leaves monitoring active in the system tray. Stop collector or quitting the app ends it and
        disconnects the gateway.
      </p>
      {asking && (
        <Confirm title="Clear saved captures?" action="Clear captures" danger act={clear} close={() => setAsking(false)}>
          Removes completed gateway records and saved Dev bodies from local storage. Usage history, daily totals, pending reviews
          and original files are kept.
        </Confirm>
      )}
    </>
  );
}
