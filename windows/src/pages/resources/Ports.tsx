import { useMemo, useState } from "react";
import { openExternal } from "../../shared/bridge";
import { Segments, Tag } from "../../shared/components/Controls";
import { Icon } from "../../shared/icons";
import { useApp } from "../../shared/state";
import { CleanButton, Fact, Owner, Search, Stack, idle, labels, matches, size, tone, useSelection, type Filter } from "./Common";
import type { Port, ResourceActions } from "./types";

type PortFilter = Filter | "conflicts";
const key = (row: Port) => [row.id, row.address, row.port].join("/");
const endpoint = (row: Port) => (row.address.includes(":") ? "[" + row.address + "]" : row.address) + ":" + row.port;

function PortDetails({ row, snapshot, navigate, request, busy, focus }: ResourceActions & {
  row: Port; focus: (port: Port) => void;
}) {
  const { setProblem } = useApp();
  const openable = row.type === "server" && ["::1","127.0.0.1"].includes(row.address) &&
    row.port != null && Number.isInteger(row.port) && row.port > 0 && row.port <= 65535;
  const canProtect = row.personal || row.kind === "ready";
  const related = row.conflict ? snapshot.ports.filter(other => other.conflict && other.id !== row.id &&
    (other.port === row.port || (other.project === row.project && other.tool === row.tool))) : [];
  const listeners = snapshot.ports.filter(other => other.id === row.id);
  return <>
    <header className="side-head"><h2>Port {row.port}</h2><Tag tint={tone[row.kind]}>{labels[row.kind]}</Tag></header>
    <div className="port-info">
      <div className="port-address">
        {openable ? <button className="label text-action" onClick={() =>
          void openExternal("http://" + endpoint(row)).catch(e => setProblem(String(e)))}>
          {endpoint(row)} <Icon name="arrow.up.right" size={12} />
        </button> : <b className="selectable">{endpoint(row)}</b>}
      </div>
      {related.length > 0 && <div className="port-route" aria-label="Potential conflicts">
        {[row, ...related].map(port => <button key={key(port)} aria-pressed={row === port} onClick={() => focus(port)}>
          <Stack main={<b>{port.port}</b>} sub={"PID " + port.pid} />
        </button>)}
      </div>}
      <p>{row.reason}</p>
      <Fact label="Service">{row.tool || row.name}</Fact>
      <Fact label="Process ID">{row.pid ?? "—"}</Fact>
      <Fact label="Project">{row.project || "—"}</Fact>
      <Fact label="Agent"><Owner agent={row.agent} /></Fact>
      <Fact label="Memory">{size(row.mb)}</Fact>
      <Fact label="Idle">{idle(row)}</Fact>
      {listeners.length > 1 && <Fact label="All listeners">{listeners.map(endpoint).join(", ")}</Fact>}
      {snapshot.rows.some(process => process.id === row.id) &&
        <button className="label text-action port-jump" onClick={() => navigate("Processes", row.id)}>
          Show in Processes <Icon name="chevron.right" size={10} />
        </button>}
    </div>
    {canProtect && <div className="port-protect">
      <button className="command" disabled={busy}
        onClick={() => request({ action: "protect", id: row.id, enabled: !row.personal })}>
        <Icon name="shield" size={14} />{row.personal ? "Remove protection" : "Protect service"}
      </button>
    </div>}
  </>;
}

export function Ports(props: ResourceActions) {
  const { snapshot, jump, busy, request } = props;
  const rows = snapshot.ports;
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<PortFilter>("all");
  const [sort, setSort] = useState<"port" | "mb">("port");
  const [descending, setDescending] = useState(false);
  const [focus, setFocus] = useState(() => {
    const row = rows.find(port => port.id === jump) ?? rows.find(port => port.conflict);
    return row && key(row);
  });
  const conflicts = useMemo(() => rows.filter(row => row.conflict), [rows]);
  const visible = useMemo(() => rows.filter(r => (filter === "all" || filter === r.kind || (filter === "conflicts" && r.conflict))
    && matches(query, endpoint(r), r.pid, r.project, r.agent, r.tool, r.name))
    .sort((a,b) => ((a[sort] ?? 0) - (b[sort] ?? 0)) * (descending ? -1 : 1)), [rows, filter, query, sort, descending]);
  const active = visible.find(row => key(row) === focus) ?? visible[0];
  const { selected, all, mark } = useSelection(props.selection, rows, visible, false);
  function show(filter: PortFilter, row?: Port) {
    setQuery("");
    setFilter(filter);
    if (row) setFocus(key(row));
  }
  function header(field: typeof sort, title: string) {
    return <button className="label" data-port-sort={field} aria-label={"Sort by " + title} onClick={() => {
      setDescending(sort === field ? !descending : field === "mb");
      setSort(field);
    }}>{title}{sort === field && <Icon name={descending ? "arrow.down" : "arrow.up"} size={11} />}</button>;
  }

  return <div className="port-manager">
    <section className="port-main" aria-label="Local ports">
      <header className="list-tools">
        <h1>Listeners <span className="secondary">{rows.length}</span></h1>
        <Segments<PortFilter> label="Filter ports" value={filter} onChange={setFilter}
          items={[["all","All"],["conflicts","Conflicts"],["ready","Ready"],["protected","Protected"],["review","Review"]]} />
        <span className="spacer" /><Search label="Search ports" value={query} change={setQuery} />
      </header>
      {conflicts.length ? <div className="port-alert collision">
        <Icon name="exclamationmark.triangle.fill" size={14} /><b>{conflicts.length} listeners with potential conflicts</b>
        <span className="secondary cut">Check the owner before stopping a service.</span><span className="spacer" />
        <button className="text-action" onClick={() => show("conflicts", conflicts[0])}>Review</button>
      </div> : <div className="port-alert">
        <Icon name="checkmark" size={13} /><b>{rows.length ? "No potential conflicts detected" : "No listeners found"}</b>
      </div>}
      <div className="port-head">
        {all}{header("port", "Port")}<span>Service</span><span>Project / Agent</span>{header("mb", "Memory")}<span>Status</span>
      </div>
      <div className="port-rows">
        {visible.map(row => <div key={key(row)} className={"port-line" + (active === row ? " chosen" : "")}>
          {mark(row, "port " + row.port)}
          <button className="port-row" aria-pressed={active === row} onClick={() => setFocus(key(row))}>
            <span className="label"><b>{row.port}</b>
              {row.conflict && <span className="gold" title="Potential port conflict"><Icon name="exclamationmark.triangle.fill" size={13} /></span>}
            </span>
            <Stack main={row.name} sub={row.pid ? "PID " + row.pid : row.tool} />
            <Stack main={row.project || "—"} sub={<Owner agent={row.agent} />} />
            <span className="port-memory">{size(row.mb)}</span>
            <Tag tint={tone[row.kind]}>{labels[row.kind]}</Tag><Icon name="chevron.right" size={10} />
          </button>
        </div>)}
        {!visible.length && <div className="blank secondary">
          <b>No matching ports</b>
          {!!rows.length && <button className="text-action" onClick={() => show("all")}>Show all ports</button>}
        </div>}
      </div>
      <footer className="port-actions" aria-live="polite">
        <span className="hint cut">Stopping a server closes all its listeners.</span>
        <span className="spacer" /><b>{selected.length} selected</b>
        <CleanButton items={selected} busy={busy} noun="server" submit={ids => {
          const chosen = new Set(ids);
          const bindings = rows.flatMap(({ id, address, port }) => chosen.has(id) && port != null ? [{ id, address, port }] : []);
          request({ action: "stop", ids, bindings });
        }} />
      </footer>
    </section>
    <aside className="port-detail" aria-label="Listener details">
      {active ? <PortDetails {...props} row={active} focus={row => show("conflicts", row)} /> :
        <div className="blank secondary">Select a listener to see details.</div>}
    </aside>
  </div>;
}
