import { useState, type ReactNode } from "react";
import { hub } from "../bridge";
import { addDays, clockTime, fullDay, midnight, number, shortBytes } from "../format";
import { Icon, type IconName } from "../icons";
import { useRead } from "../read";
import { agentName } from "../rules";
import { NETWORK_PERIODS, useApp } from "../state";
import type { Flow, FlowPage } from "../types";
import { FirstRead } from "./Blank";
import { Caption, Tag } from "./Controls";
import { FlowDetail, flowTint } from "./FlowDetail";
import { Pager } from "./Pager";
import { ModelName } from "./SeriesMark";

/** The requests through the gateway in a period up to now, or on one day of the calendar. */
export function TrafficList({ day, recorded = 0, children }: {
  day?: Date;
  /** Requests that the calendar counts for the day, including those whose details have expired. */
  recorded?: number;
  /** Goes to another day. */
  children?: ReactNode;
}) {
  const { filters, gatewayFields, hostState, openCapture, reportFooter, search, setTrace, view } = useApp();
  const { networkPeriod: period } = view;
  const back = NETWORK_PERIODS[period];
  const { app, model, project } = filters;
  const scope = day
    ? { app, model, project, start: day.getTime(), end: addDays(day, 1).getTime() }
    : { app, ...gatewayFields, start: back === null ? 0 : addDays(midnight(new Date()), -back).getTime() };
  const list = JSON.stringify([scope, search]);
  const [page, setPage] = useState({ list, offset: 0 });
  const offset = page.list === list ? page.offset : 0;
  const turn = (to: number) => setPage({ list, offset: to });

  const { answer, issue, previous } = useRead(
    JSON.stringify([list, offset]),
    () => hub<FlowPage>("flows", { ...scope, search, offset }),
    ({ count }) => {
      if (offset && offset >= count) turn(0);
      // The calendar tells it for its days.
      if (!day) reportFooter({ updated: Date.now(), summary: "Provider connection bytes", lost: null });
    },
  );
  const flows = previous ? null : answer;
  const [chosen, setChosen] = useState<Flow | null>(null);
  const gateway = hostState?.gateway;
  return (
    <div className="traffic">
      <div className="bar">
        <Caption
          icon="arrow.up.arrow.down"
          title={day ? fullDay(day) : "Provider connections"}
          count={day && !flows?.count ? null : flows?.count}
        />
        {gateway && (
          <Tag tint={gateway.state === "Listening" ? "var(--aqua)" : "var(--secondary-ink)"}>{gateway.state}</Tag>
        )}
        <span className="spacer" />
        {children ?? <span className="hint" title="TCP payload, including HTTP and TLS overhead">Retained requests only</span>}
        <button className="command" onClick={() => openCapture("Capture")}>Capture &amp; approvals</button>
      </div>
      <div className="hairline" />
      {flows && flows.count > 0 && (
        <>
          <Totals flows={flows} />
          <div className="hairline" />
          {day && (
            <>
              <div className="bar hint">
                Retained requests only
                <span className="spacer" />
                TCP payload · includes HTTP and TLS overhead
              </div>
              <div className="hairline" />
            </>
          )}
        </>
      )}
      {issue ? (
        <p className="danger">Could not load gateway traffic.</p>
      ) : !flows ? (
        <FirstRead>Reading the gateway traffic…</FirstRead>
      ) : flows.records.length ? (
        <>
          {!day && (
            <div className="flow-head hint">
              <span>Agent / Time</span><span>Host / IP</span><span>Model / Session</span>
              <span className="amounts">Sent / Received</span><span className="state">Status</span>
            </div>
          )}
          {flows.records.map((flow) => <FlowRow key={flow.id} flow={flow} open={() => setChosen(flow)} />)}
          <Pager count={flows.count} offset={offset} onTurn={turn} />
        </>
      ) : !day ? (
        <GatewayEmpty />
      ) : (
        <NetworkEmpty {...dayReason(day, recorded, gateway?.config.days, { app, model, project, search })} />
      )}
      {chosen && (
        <FlowDetail
          flow={chosen}
          close={() => setChosen(null)}
          openTrace={() => {
            setChosen(null);
            setTrace({ app: chosen.app, thread: chosen.session, anchor: chosen.event });
          }}
        />
      )}
    </div>
  );
}

interface Reason {
  icon?: IconName;
  title: string;
  note: string;
  reset?: boolean;
}

function dayReason(day: Date, recorded: number, kept: number | undefined, { app, model, project, search }: {
  app: string;
  model: string;
  project: string;
  search: string;
}): Reason {
  const expired = kept !== undefined && day.getTime() < Date.now() - kept * 86_400_000;
  // Search and project filters only see retained details, so their totals cannot establish expiry.
  if (expired && recorded && !search && !project) {
    return {
      icon: "clock",
      title: "Request details of this day have expired",
      note: "Its recorded totals stay in the calendar above.",
    };
  }
  if (app || model || project || search) {
    return {
      title: "No matching gateway requests",
      note: expired ? "Try a more recent day." : "Try another day or clear the current filters.",
      reset: !expired,
    };
  }
  return {
    title: "No gateway traffic recorded on this day",
    note: "Only agents started with a launch command from Capture & approvals go through the gateway.",
  };
}

function GatewayEmpty() {
  const { filters, gatewayFields, hostState, search, updateView, view } = useApp();
  const gateway = hostState?.gateway;
  if (search || filters.app || gatewayFields.model || gatewayFields.session) {
    return <NetworkEmpty title="No matching gateway requests" note="Try a different search or clear the filters." reset />;
  }
  if (!gateway) return <NetworkEmpty title="Gateway unavailable" note="Waiting for the collector to reconnect." />;
  if (!gateway.config.enabled) {
    return <NetworkEmpty title="Gateway is off" note="Enable the gateway in Capture & approvals to start recording requests." />;
  }
  if (gateway.state !== "Listening") {
    return <NetworkEmpty title="No recorded requests" note="Start the collector to resume gateway monitoring." />;
  }
  if (view.networkPeriod !== "Retained") {
    return (
      <NetworkEmpty title="No requests in this period" note="Select a longer period to check for earlier requests.">
        <button className="command" onClick={() => updateView({ networkPeriod: "Retained" })}>Show all retained</button>
      </NetworkEmpty>
    );
  }
  return (
    <NetworkEmpty
      title="Waiting for gateway traffic"
      note="Use a launch command from Capture & approvals. Live direct connections appear under Sockets."
    />
  );
}

export function NetworkEmpty({ icon = "globe", title, note, reset, children }: Reason & {
  children?: ReactNode;
}) {
  const { clearFilters, setSearch } = useApp();
  return (
    <div className="empty" role="status">
      <strong className="label">
        <Icon name={icon} size={15} />
        {title}
      </strong>
      <span className="hint">{note}</span>
      {reset && <button className="command" onClick={() => { clearFilters(); setSearch(""); }}>Clear filters</button>}
      {children}
    </div>
  );
}

function Totals({ flows }: { flows: FlowPage }) {
  const { count, hosts, ips, linked, received, sent } = flows;
  const figures: [string, string, string?][] = [
    ["Sent", shortBytes(sent), "aqua"],
    ["Received", shortBytes(received), "peach"],
    ["Sites", number(hosts)],
    ["Peer IPs", number(ips)],
    ["With session", `${number(linked)} / ${number(count)}`],
  ];
  return (
    <div className="totals digits">
      {figures.map(([name, value, tint]) => (
        <span key={name}>
          <span className="hint">{name}</span>
          <b className={tint}>{value}</b>
        </span>
      ))}
    </div>
  );
}

function FlowRow({ flow, open }: { flow: Flow; open: () => void }) {
  const { app, host, ip, link, model, port, received, run, sent, session, status, ts } = flow;
  return (
    <button className="flow-row digits" onClick={open}>
      <span>
        <b>{agentName(app)}</b>
        <span className="hint">{clockTime(ts)}</span>
      </span>
      <span>
        <span className="host cut">{host}</span>
        <span className="hint cut">{ip ? `${ip}  ·  ${port}` : "No connection"}</span>
      </span>
      <span>
        <ModelName id={model} />
        <span className="hint cut">
          {session ? (link.startsWith("Inferred") ? "≈ " : "") + session : run ? "Launch  " + run.slice(0, 10) : "Unmatched"}
        </span>
      </span>
      <span className="amounts">
        <span className="aqua">↑ {shortBytes(sent)}</span>
        <span className="peach">↓ {shortBytes(received)}</span>
      </span>
      <span className="state"><Tag tint={flowTint(status)}>{status}</Tag></span>
      <Icon name="chevron.right" size={12} className="secondary" />
    </button>
  );
}
