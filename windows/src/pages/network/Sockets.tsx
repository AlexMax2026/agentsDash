import { useState } from "react";
import { dispatch } from "../../shared/bridge";
import { FirstRead } from "../../shared/components/Blank";
import { Caption, Glyph } from "../../shared/components/Controls";
import { NetworkEmpty } from "../../shared/components/TrafficList";
import { number } from "../../shared/format";
import { useRead } from "../../shared/read";
import { agentName } from "../../shared/rules";
import { useApp } from "../../shared/state";
import type { SocketRow } from "../../shared/types";

/** Windows only reports socket byte counts to administrators. */
export function Sockets() {
  const { filters: { app }, reportFooter, search } = useApp();
  const { answer, issue } = useRead(
    "sockets",
    () => dispatch<SocketRow[]>(["network"]),
    () => reportFooter({ updated: Date.now(), summary: "Open connections · TCP", lost: null }),
  );
  const [copied, setCopied] = useState("");
  if (!answer && !issue) return <FirstRead>Reading the connections…</FirstRead>;
  const rows = matching(answer ?? [], app, search);
  const header = (
    <div className="bar">
      <Caption icon="globe" title="Remote connections" count={issue ? null : rows.length} />
    </div>
  );
  if (issue || !rows.length) {
    return (
      <div className="sockets">
        {header}
        {issue ? (
          <NetworkEmpty title="Connections unavailable" note="Windows did not list them. Refresh to retry." />
        ) : app || search ? (
          <NetworkEmpty title="No matching connections" note="Try another process or address." reset />
        ) : (
          <NetworkEmpty title="No open connections" note="Open an agent to see its live connections." />
        )}
      </div>
    );
  }
  const figures: [string, number][] = [
    ["Processes", new Set(rows.map(({ pid }) => pid)).size],
    ["Remote IPs", new Set(rows.map(({ address }) => address)).size],
  ];
  return (
    <div className="sockets digits">
      {header}
      <div className="totals">
        {figures.map(([name, value]) => (
          <span key={name}>
            <span className="hint">{name}</span>
            <b>{number(value)}</b>
          </span>
        ))}
      </div>
      <div className="hairline" />
      <div className="bar socket hint">
        <span>Agent</span>
        <span>PID</span>
        <span>Remote IP</span>
        <span>Port</span>
        <span>Protocol</span>
      </div>
      {rows.map(({ address, app: agent, pid, port, process, transport }, i) => (
        <div className="socket" key={i}>
          <span>
            <strong>{agentName(agent)}</strong>
            <span className="hint cut" title={process}>{process}</span>
          </span>
          <span>{pid}</span>
          <span className="mono selectable cut" title={address}>{address}</span>
          <span>{port}</span>
          <span>{transport}</span>
          <Glyph
            name={copied === address ? "checkmark" : "doc.on.doc"}
            label="Copy IP"
            onClick={() => void navigator.clipboard.writeText(address).then(() => setCopied(address))}
          />
        </div>
      ))}
      <p className="hint">
        Processes matched by name. Windows tells the bytes of a connection only to administrators, so this list has none. IP
        addresses do not identify a specific site, model or session. Logged content bytes appear separately in Overview.
      </p>
    </div>
  );
}

/** By agent, process and address, since the system lists them in no lasting order. */
function matching(rows: SocketRow[], app: string, search: string): SocketRow[] {
  const term = search.trim().toLowerCase();
  const found = rows.filter(
    (row) =>
      (!app || row.app === app) &&
      [row.app, agentName(row.app), row.process, row.pid, row.address, row.port, row.transport]
        .join(" ")
        .toLowerCase()
        .includes(term),
  );
  return found.sort(
    (a, b) => a.app.localeCompare(b.app) || a.pid - b.pid || a.address.localeCompare(b.address) || a.port - b.port,
  );
}
