import { useEffect, useRef, useState } from "react";
import { AgentLogo } from "../../shared/components/AgentLogo";
import { Mark } from "../../shared/components/Controls";
import { clockTime, compact, countLabel, dollars, exactDay, isToday, minutes, number, percent, shortBytes, stamp } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { cachedShare, costOf } from "../../shared/models";
import { agentName } from "../../shared/rules";
import { hasLocalSession, sessionId, sessionModel, sessionOwner, sessionStatus } from "../../shared/sessions";
import { useApp } from "../../shared/state";
import { stateTint } from "../../shared/status";
import type { Trace } from "../../shared/trace";
import type { Report, SessionRow } from "../../shared/types";
import { agentMinutes, sessionName, share, splitHelp, subagentName, type Family } from "./family";

export function SessionHeader({ row, parent, family, report, control }: {
  row: SessionRow;
  parent?: SessionRow;
  family?: Family;
  report: Report | null;
  control: Trace["control"];
}) {
  const { computers, updateView } = useApp();
  const { app, model, parent: parentID, state, thread } = row;
  const owner = sessionOwner(row, computers);
  const local = hasLocalSession(row);
  const subagent = !!parentID;
  const name = subagent ? subagentName(row) : sessionName(row);
  const { last } = family?.root === row ? family.stats : row.stats;
  const info = report?.sessionInfo;
  const models = [model, ...(report?.modelUsage ?? []).map((usage) => usage.name).filter((other) => other !== model)];
  const { copy, message } = useCopy();

  const item = (label: string, value: string | null | undefined, kind: string) => (
    <button className={kind} disabled={!value} aria-label={"Copy " + label}
      title={value ? "Copy " + label + " · " + value : "Not recorded"}
      onClick={({ currentTarget }) => copy(label, value!, currentTarget)}>
      <span>{kind === "path" ? "Path" : label}</span>
      <code className="cut"><bdi>{value || "—"}</bdi></code>
      <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" aria-hidden="true">
        <rect x="5" y="5" width="9" height="9" rx="2" /><path d="M10 4V3a1 1 0 0 0-1-1H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h1" />
      </svg>
    </button>
  );

  return (
    <header className="session-header">
      <AgentLogo app={app} size={28} />
      <div className="session-name">
        <div className="line identity">
          <b className="cut" title={name}>{name}</b>
          <span className="secondary source cut"
            title={[owner, "Latest model first", models.map(id => id || "Unknown").join(", ")].filter(Boolean).join(" · ")}>
            {[owner, subagent ? "Subagent" : agentName(app), sessionModel(row)].filter(Boolean).join(" · ")}
          </span>
          <span className="line live">
            <Mark tint={stateTint(row)}>{sessionStatus(row)}</Mark>
            {state === "Working" && control && <Follow {...control} />}
          </span>
          <span className="last hint digits" title={stamp(last)}>
            Last call {last !== null && !isToday(last) && exactDay(last) + " "}
            {clockTime(last)}
          </span>
        </div>
        <div className="metadata hint digits" title={info ? "Log file · " + number(info.fileBytes) + " bytes" : undefined}>
          {parent && (
            <button className="crumb" title={"Open the session that started it · " + sessionName(parent)}
              onClick={() => updateView({ sessionId: sessionId(parent) })}>
              <Icon name="chevron.left" size={11} />
              <span className="cut">{sessionName(parent)}</span>
            </button>
          )}
          {local && item("Project ID", info?.projectID, "project-id")}
          {item(subagent ? "Subagent ID" : "Session ID", thread, "thread-id")}
          {local && item("Project path", info?.projectPath, "path")}
          {!local && info?.asOf != null && <span>File as of {clockTime(info.asOf, false)} · {shortBytes(info.fileBytes)}</span>}
          {!parent && parentID && <span title={`Started by session ${parentID}, which is not on this page`}>Subagent</span>}
        </div>
      </div>
      <Figures row={row} family={family} />
      <span className="copy-result glass-panel" role="status">{message}</span>
    </header>
  );
}

function Follow({ name, help, act }: NonNullable<Trace["control"]>) {
  if (name === "Latest") return <button className="aqua" title={help} onClick={act}>{name}</button>;
  const paused = name === "Resume";
  return (
    <button className="follow" title={help} aria-label={help} onClick={act}>
      <Icon name={paused ? "play.fill" : "pause.circle.fill"} size={paused ? 12 : 14} />
    </button>
  );
}

/** Calls and minutes reflect the active filters. */
function Figures({ row, family }: { row: SessionRow; family?: Family }) {
  const whole = family?.root === row && family.subagents.length ? family : undefined;
  const stats = whole?.stats ?? row.stats;
  const { first, last, responses, tools, tokens } = stats;
  const tokenHelp = whole ? splitHelp(whole)
    : family && family.root !== row ? `${number(tokens)} tokens · ${percent(share(tokens, family.stats.tokens), 1)} of the session`
    : `${number(tokens)} tokens`;
  const time = whole && agentMinutes(whole);
  const figures: [string, string, string][] = [
    ["Tokens", compact(tokens, 4), tokenHelp],
    ["Token hit rate", percent(cachedShare(stats), 1), "Cached input tokens divided by all input tokens"],
    ["Cost", dollars(costOf(stats)), "Estimated at list prices or the prices you set"],
    ["Model calls", number(responses), countLabel(responses, "model call") + " · " + countLabel(tools, "tool call")],
    time
      ? ["Agent time", minutes(time.all), `Main agent ${minutes(time.main)} · subagents ${minutes(time.rest)}, partly at the same time`]
      : ["Active time", minutes(row.stats.minutes), `Minutes with activity · ${stamp(first)} – ${stamp(last)}`],
  ];
  return (
    <div className="session-figures digits">
      {figures.map(([label, value, help]) => (
        <div key={label} title={help}>
          <span className="hint">{label}</span> <b>{value}</b>
        </div>
      ))}
    </div>
  );
}

function useCopy() {
  const [message, setMessage] = useState("");
  const timer = useRef(0);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async (label: string, value: string, button: HTMLElement): Promise<boolean> => {
    let copied = true;
    try {
      await navigator.clipboard.writeText(value);
    } catch {
      copied = false;
      if (button.isConnected) getSelection()?.selectAllChildren(button.querySelector("code")!);
    }
    if (!button.isConnected) return false;
    setMessage(copied ? label + " copied" : "Text selected. Press Ctrl+C to copy.");
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setMessage(""), copied ? 1600 : 3800);
    return copied;
  };
  return { copy, message };
}
