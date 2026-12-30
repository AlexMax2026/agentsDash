import { useLayoutEffect, useRef, type ReactNode } from "react";
import { AgentLogo } from "../../shared/components/AgentLogo";
import { tipOf, useTip } from "../../shared/components/TipLayer";
import { clockTime, compact, dollars, minutes, number, shortDay } from "../../shared/format";
import { Icon, type IconName } from "../../shared/icons";
import { sessionOwner } from "../../shared/sessions";
import { useApp, type OverviewSelection } from "../../shared/state";
import type { OverviewSession } from "../../shared/types";
import { MINUTE } from "./hour";
import { PageLink } from "./PageLink";
import { useSelection } from "./selection";

const LIMIT = 60;
const SORTS: Record<OverviewSelection["sort"], { hint: string; key: (session: OverviewSession) => number }> = {
  Status: { hint: "status, sessions that need attention first", key: (s) => -s.urgency },
  Recent: { hint: "last activity", key: (s) => s.last },
  Cost: { hint: "cost", key: (s) => s.usd },
  Tokens: { hint: "tokens", key: (s) => s.tokens },
  Time: { hint: "agent time, subagents included", key: (s) => s.minutes },
};
const STATES = ["Attention", "Ready for input", "Working"] as const;

export function listed(sessions: OverviewSession[], { state, sort, ascending }: OverviewSelection): OverviewSession[] {
  const { key } = SORTS[sort];
  const rows = sessions
    .filter((session) => !state || session.state === state)
    .sort((a, b) => key(b) - key(a) || b.last - a.last);
  return ascending ? rows.reverse() : rows;
}

export function age(ms: number): string {
  const passed = Math.floor(Math.max(0, ms) / MINUTE);
  if (passed < 1) return "now";
  if (passed < 60) return passed + "m";
  return passed < 1440 ? Math.floor(passed / 60) + "h" : Math.floor(passed / 1440) + "d";
}

export function OverviewSessions({ sessions, now, span }: {
  sessions: OverviewSession[];
  now: number;
  /** What a session shows when it opens. */
  span: { start: number; end: number };
}) {
  const { navigate, setTrace } = useApp();
  const [selection, select] = useSelection();
  const { state, sort, ascending } = selection;
  const rows = listed(sessions, selection);
  const shown = rows.slice(0, LIMIT);
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    list.current!.scrollTop = 0;
  }, [state, sort, ascending]);
  const openSessions = () => navigate("sessions");
  return (
    <aside className="sessions" aria-label="Sessions">
      <div className="sessions-head">
        <PageLink title="Sessions" open={openSessions} />
        <span className="spacer" />
        {STATES.map((key) => {
          const count = number(sessions.filter((session) => session.state === key).length);
          return (
            <button
              key={key}
              className="group"
              aria-pressed={key === state}
              aria-label={`${key}, ${count}`}
              title={key === state ? "Show all sessions" : "Show only: " + key}
              onClick={() => select({ state: key === state ? null : key })}
            >
              <SessionMark state={key} />
              {count}
            </button>
          );
        })}
      </div>
      <div className="sorting" role="group" aria-label="Order">
        {(Object.keys(SORTS) as OverviewSelection["sort"][]).map((key) => (
          <button
            key={key}
            aria-pressed={key === sort}
            title={key === sort ? "Reverse the order" : "Sort by " + SORTS[key].hint}
            onClick={() => select({ sort: key, ascending: key === sort && !ascending })}
          >
            {key}
            {key === sort && <Icon name={ascending ? "arrow.up" : "arrow.down"} size={12} weight={1.4} />}
          </button>
        ))}
      </div>
      <div className="hairline" />
      <div className="list" ref={list}>
        {!rows.length && (
          <div className="hint">{state ? "None in the last 7 days" : "No sessions in the last 7 days"}</div>
        )}
        {shown.map((session) => (
          <Row
            key={session.app + "/" + session.thread}
            session={session}
            sort={sort}
            now={now}
            open={() => setTrace({ app: session.app, thread: session.thread, ...span })}
          />
        ))}
        {rows.length > LIMIT && (
          <button className="rest" title="Open Sessions" onClick={openSessions}>
            +{number(rows.length - LIMIT)} more
          </button>
        )}
      </div>
    </aside>
  );
}

function Row({ session, sort, now, open }: {
  session: OverviewSession;
  sort: OverviewSelection["sort"];
  now: number;
  open: () => void;
}) {
  const { computers } = useApp();
  const { app, last, project, running, status, subagents, tokens, usd } = session;
  const folder = project || "Unknown";
  const title = session.title || folder;
  const place = [sessionOwner(session, computers), session.title && folder].filter(Boolean).join(" · ");
  const state = status === "Last active" ? `${status} ${clockTime(last, false)}` : status;
  const describe = () => {
    const day = new Date(last);
    const today = day.toDateString() === new Date(now).toDateString();
    const rows: [string, string][] = [
      ["Status", state],
      ["Last activity", (today ? "" : shortDay(day) + ", ") + clockTime(last, false)],
      ["Cost", dollars(usd)],
      ["Tokens", compact(tokens)],
      ["Agent time", minutes(session.minutes)],
    ];
    if (subagents) rows.push(["Subagents", number(subagents) + (running ? ` (${running} running)` : "")]);
    return tipOf(title, rows);
  };
  return (
    <button className="session" aria-label={`${title}, ${state}`} onClick={open} {...useTip()(describe)}>
      <SessionMark state={session.state} />
      <span className="names">
        <b className="cut">{title}</b>
        <span>
          <AgentLogo app={app} size={14} named />
          {place && <span className="cut" title={place}>{place}</span>}
          <span>{age(now - last)}</span>
          {running > 0 && <span className="aqua">+{running}</span>}
          <span className="value">
            {sort === "Tokens" ? compact(tokens) : sort === "Time" ? minutes(session.minutes) : dollars(usd)}
          </span>
        </span>
      </span>
    </button>
  );
}

function SessionMark({ state }: Pick<OverviewSession, "state">): ReactNode {
  const symbol = (name: IconName, ink: string) => (
    <span className="mark" style={{ color: `var(--${ink})` }}>
      <Icon name={name} size={15} weight={1.45} />
    </span>
  );
  switch (state) {
    case "Attention":
      return symbol("hand.raised.fill", "gold");
    case "Ready for input":
      return symbol("text.bubble", "aqua");
    case "Ended in error":
      return symbol("exclamationmark.triangle", "danger");
    case "Quiet":
      return (
        <span className="mark">
          <i className="idle" />
        </span>
      );
    default:
      return (
        <span className="mark aqua">
          <svg width={16} height={16} fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" aria-hidden="true">
            <circle cx={8} cy={8} r={5.6} strokeOpacity={0.28} />
            <path className="turning" d="M8 2.4A5.6 5.6 0 0 1 13.6 8" />
          </svg>
        </span>
      );
  }
}
