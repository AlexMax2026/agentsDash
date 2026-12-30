import { useMemo, useState } from "react";
import { startupSettings } from "../../shared/bridge";
import { Tag } from "../../shared/components/Controls";
import { countLabel, fixed } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { useApp } from "../../shared/state";
import { Dialog, Fact, Owner, Stack, idle, kinds, labels, size, tone, total, type Filter } from "./Common";
import type { Entry, ResourceActions } from "./types";

export function ProcessTitle({ row }: { row: Entry }) {
  return <span className="name">
    <span className="product process-mark" style={{ color: tone[row.kind] }}>
      <Icon name={row.port || row.type === "browser" ? "globe" : "terminal"} size={18} />
    </span>
    <Stack main={row.name} sub={[row.tool, row.port ? "Port " + row.port : row.count > 1 ?
      countLabel(row.count - 1, "helper") : row.pid ? "PID " + row.pid : ""].filter(Boolean).join(" · ")} />
  </span>;
}

type InspectorProps = ResourceActions & {
  active?: Entry;
  filter: Filter;
  search: (query: string, status: Filter) => void;
  close: () => void;
};

export function ProcessInspector(props: InspectorProps) {
  const { snapshot, filter, search, active: row } = props;
  const [details, setDetails] = useState(false);
  const used = snapshot.total != null && snapshot.available != null ? snapshot.total - snapshot.available : null;
  const parts = kinds.map(kind => ({
    kind, label: labels[kind], mb: total(snapshot.rows.filter(r => r.kind === kind)), color: tone[kind],
  }));
  const other = [
    { label: "Other", mb: used == null ? null : Math.max(0, used - total(snapshot.rows)), color: "var(--mauve)" },
    { label: "Available", mb: snapshot.available, color: "var(--fill-track)" },
  ];
  return <aside className="process-context">
    <div id="memory">
      <div className="memory-total">
        <button id="ready-total" onClick={() => search("", "ready")}><b className="aqua">{size(parts[0].mb)}</b> ready</button>
        <button className="hint" onClick={() => setDetails(true)} title="Memory in use">
          {size(used)} / {size(snapshot.total)} <Icon name="info.circle" size={12} />
        </button>
      </div>
      <div className="memory-track" aria-label="Memory by status">
        {parts.filter(p => p.mb).map(p => {
          const label = p.label + " · " + size(p.mb);
          return <button key={p.kind} title={label} aria-label={label} aria-pressed={filter === p.kind}
            style={{ flexGrow: p.mb, backgroundColor: p.color, color: p.color }}
            onClick={() => search("", filter === p.kind ? "all" : p.kind)} />;
        })}
        {other.map(p => p.mb ? <span key={p.label} title={p.label + " · " + size(p.mb)}
          style={{ flexGrow: p.mb, backgroundColor: p.color }} /> : null)}
      </div>
    </div>
    <div id="side">{row ? <Details {...props} row={row} /> : <Ranks {...props} />}</div>
    {details && <Dialog title="Memory in use" close={() => setDetails(false)}>
      {[...parts, ...other].map(p => <Fact key={p.label} label={p.label}>{size(p.mb)}</Fact>)}
      <p>Working sets may include shared memory. The amount released can be smaller than the total shown.</p>
    </Dialog>}
  </aside>;
}

function Details({ row, navigate, request, busy, close }: InspectorProps & { row: Entry }) {
  const ready = row.kind === "ready";
  return <>
    <header className="side-head">
      <button className="text-action label" onClick={close}><Icon name="chevron.left" size={11} />Top memory users</button>
      <Tag tint={tone[row.kind]}>{labels[row.kind]}</Tag>
    </header>
    <div className="details">
      <div className="detail-title"><ProcessTitle row={row} /></div>
      <h2>{ready ? "Ready to close" : "Kept open"}</h2>
      <p>{row.reason}</p>
      <div className="detail-links">
        {row.port && <button className="text-action" onClick={() => navigate("Ports", row.id)}>
          Port {row.port}<Icon name="arrow.up.right" size={11} />
        </button>}
        {(ready || row.personal) && <button className="text-action" disabled={busy}
          onClick={() => request({ action: "protect", id: row.id, enabled: !row.personal })}>
          {row.personal ? "Remove protection" : "Protect group"}
        </button>}
      </div>
      <Fact label="Agent"><Owner agent={row.agent} /></Fact>
      <Fact label="Project">{row.project || "—"}</Fact>
      <Fact label="Session">{row.session || "Unverified"}</Fact>
      <Fact label="Tool">{row.tool}</Fact>
      <Fact label="CPU">{row.cpu == null ? "—" : fixed(row.cpu, 1) + "%"}</Fact>
      <Fact label="Memory">{size(row.mb)}</Fact>
      <Fact label="Idle">{idle(row)}</Fact>
      <Fact label="Process ID">{row.pid ?? "—"}</Fact>
      <Fact label="Helpers">{Math.max(0,row.count - 1)}</Fact>
      <h2>Cleanup</h2>
      <p>{ready ? "Activity is checked again before closing. The memory released may be lower than the amount shown."
        : "Excluded from manual and automatic cleanup."}</p>
    </div>
  </>;
}

function Ranks({ snapshot: { ranks, rows }, search }: InspectorProps) {
  const { setProblem } = useApp();
  const max = Math.max(1, ...ranks.map(r => r.mb));
  const ranked = useMemo(() => ranks.map(group => {
    const matching = rows.filter(r => r.name === group.name || r.tool === group.name);
    const sections = kinds.map(kind => ({ mb: total(matching.filter(r => r.kind === kind)), color: tone[kind] }));
    const amount = total(matching);
    sections.push({ mb: Math.max(0, group.mb - amount), color: "var(--mauve)" });
    return { group, sections, basis: Math.max(group.mb, amount, 1), clickable: matching.length > 0 };
  }), [ranks, rows]);
  return <>
    <header className="side-head">
      <h2>Top memory users</h2>
      <button className="text-action" onClick={() => void startupSettings().catch(e => setProblem(String(e)))}>Startup apps</button>
    </header>
    <div className="rank-list">
      {!ranks.length && <div className="blank secondary">No memory readings available</div>}
      {ranked.map(({ group, sections, basis, clickable }, index) => {
        const Bar = clickable ? "button" : "div";
        return <Bar className="rank-item" key={group.name} onClick={clickable ? () => search(group.name, "all") : undefined}>
          <span className="rank-num">{index+1}</span>
          <span><span className="rank-name"><span className="cut">{group.name}</span><b>{size(group.mb)}</b></span>
            <span className="rail" style={{ width: group.mb / max * 100 + "%" }}>
              {sections.map(({ mb, color }) =>
                <i key={color} style={{ width: 100 * mb / basis + "%", background: color }} />)}
            </span>
          </span>
        </Bar>;
      })}
    </div>
    <div className="rank-key secondary">Top 12 · Includes protected groups</div>
  </>;
}
