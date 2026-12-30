import { useMemo, useState } from "react";
import { Icon, type IconName } from "../../shared/icons";
import { CleanButton, Dialog, Fact, FilterBar, Search, Stack, labels, matches, size, tone, total, useSelection, type Filter } from "./Common";
import type { Artifact, Inventory, ResourceActions } from "./types";

type Props = ResourceActions & { inventory: Inventory };
type SortKey = "mb" | "days" | "project" | "name";
type Finding = Inventory["findings"][number];
const types: Record<string, [string, IconName, string]> = {
  builds: ["Builds", "wrench.and.screwdriver", "aqua"],
  packages: ["Dependencies", "shippingbox", "mauve"],
  docker: ["Docker", "cube", "sky"],
  work: ["Workspaces", "arrow.triangle.branch", "peach"],
  logs: ["Agent logs", "doc.text", "gold"],
  models: ["Local models", "square.stack.3d.up", "secondary-ink"],
};
const age = (days: number) => days < 0 ? "Unknown" : days === 0 ? "Today" : days + "d ago";

function Title({ row }: { row: Artifact }) {
  const [label, icon, color] = types[row.type] ?? types.work;
  return <span className="name">
    <span className="storage-icon" title={label} style={{ color: "var(--" + color + ")" }}><Icon name={icon} size={16} /></span>
    <Stack main={row.name} sub={row.path} />
  </span>;
}

function Badge({ row }: { row: Artifact }) {
  return <span className="storage-kind" style={{ color: tone[row.kind] }}>{labels[row.kind]}</span>;
}

function Details({ row, inventory, close }: { row: Artifact; inventory: Inventory; close: () => void }) {
  return <>
    <header className="side-head">
      <button className="text-action label" onClick={close}><Icon name="chevron.left" size={11} />Workspace health</button>
      <Badge row={row} />
    </header>
    <div className="details">
      <div className="detail-title"><Title row={row} /></div>
      <Fact label="Project">{row.project || "—"}</Fact>
      <Fact label="Last modified">{age(row.days)}</Fact>
      <Fact label="Logical size">{size(row.mb)}</Fact>
      <Fact label="Path">{row.path}</Fact>
      {row.type === "docker" && <>
        <h2>Docker storage</h2>
        {inventory.rows.filter(r => r.type === "docker").map(r => <Fact key={r.id} label={r.path}>{size(r.mb)}</Fact>)}
      </>}
      <h2>{row.kind === "ready" ? "Cleanup preview" : "Retention reason"}</h2>
      <p>{row.reason}</p>
    </div>
  </>;
}

function Health({ inventory, navigate, snapshot, type, choose, reviewed, toggle }: Props & {
  type: string; choose: (type: string) => void; reviewed: Set<string>; toggle: (id: string) => void;
}) {
  const [finding, setFinding] = useState<Finding>();
  const { rows, diskFree, diskTotal, findings } = inventory;
  const pending = findings.filter(f => !reviewed.has(f.id)).length;
  const sizes = useMemo(() => Object.entries(types).map(([key,[name,,color]]) =>
    ({ key, name, color, mb: total(rows.filter(r => r.type === key)) })).filter(t => t.mb).sort((a,b) => b.mb-a.mb), [rows]);
  const disk = snapshot.prefs.disk;
  const low = diskFree != null && diskFree < disk * 1000;
  return <>
    <header className="side-head"><h2>Workspace health</h2>
      <span className={pending ? "gold" : "aqua"}>{pending ? pending + " to review" : findings.length ? "Reviewed" : "No findings"}</span>
    </header>
    <div className="storage-health">
      {findings.map(f => <button key={f.id} onClick={() => setFinding(f)}>
        <span className={reviewed.has(f.id) ? "aqua" : "gold"}>
          <Icon name={reviewed.has(f.id) ? "checkmark" : "exclamationmark.triangle"} size={15} />
        </span>
        <Stack main={f.title} sub={[f.name, f.project].filter(Boolean).join(" · ")} /><Icon name="chevron.right" size={10} />
      </button>)}
    </div>
    <div className="storage-capacity">
      <Fact label="System drive">{diskFree == null ? "Unknown" : size(diskFree) + " free"}</Fact>
      {diskFree != null && !!diskTotal && <div className="storage-meter">
        <i style={{ width: 100 * (1 - diskFree / diskTotal) + "%", background: low ? "var(--gold)" : "var(--sky)" }} />
      </div>}
      <button className="text-action" onClick={() => navigate("Automation")}>
        {diskFree == null ? "" : low ? "Below " : "At or above "}{disk} GB alert threshold <Icon name="chevron.right" size={10} />
      </button>
    </div>
    <div className="side-head"><h2>By type</h2><b>{size(total(rows))}</b></div>
    <div className="storage-sizes">
      {sizes.map(t => <button key={t.key} aria-pressed={type === t.key} onClick={() => choose(t.key === type ? "" : t.key)}>
        <span>{t.name}<b>{size(t.mb)}</b></span>
        <span className="storage-meter"><i style={{ width: t.mb / sizes[0].mb * 100 + "%", background: "var(--" + t.color + ")" }} /></span>
      </button>)}
    </div>
    {finding && <Dialog title={finding.title} close={() => setFinding(undefined)}
      action={reviewed.has(finding.id) ? "Mark unread" : "Mark reviewed"} apply={() => toggle(finding.id)}>
      <Fact label="Name">{finding.name}</Fact><Fact label="Project">{finding.project}</Fact><Fact label="Path">{finding.path}</Fact>
      <p>{finding.advice}</p>
      <p>This marks the finding for this view only. System settings and files stay unchanged.</p>
    </Dialog>}
  </>;
}

export function Storage(props: Props) {
  const { inventory, request, busy } = props;
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [type, setType] = useState("");
  const [sort, setSort] = useState<SortKey>("mb");
  const [descending, setDescending] = useState(true);
  const [detail, setDetail] = useState<string>();
  const [reviewed, setReviewed] = useState(new Set<string>());
  const visible = useMemo(() => inventory.rows.filter(row => (filter === "all" || row.kind === filter) && (!type || type === row.type) &&
    matches(query, row.name, row.project, row.path, types[row.type]?.[0])).sort((a,b) => {
    if (sort === "days" && (a.days < 0 || b.days < 0)) return Number(a.days < 0) - Number(b.days < 0);
    const left = a[sort], right = b[sort];
    return (typeof left === "number" && typeof right === "number" ? left - right :
      String(left).localeCompare(String(right))) * (descending ? -1 : 1);
  }), [inventory.rows, type, query, filter, sort, descending]);
  const { selected, mark, all } = useSelection(props.selection, inventory.rows, visible);
  const active = visible.find(row => row.id === detail);
  function header(key: SortKey, label: string) {
    return <button data-sort={key} aria-label={"Sort by " + label} onClick={() => {
      setDescending(sort === key ? !descending : key === "mb");
      setSort(key);
    }}>{label}{sort === key && <Icon name={descending ? "arrow.down" : "arrow.up"} size={11} />}</button>;
  }
  function toggle(id: string) {
    const next = new Set(reviewed);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setReviewed(next);
  }
  const filtered = type || query || filter !== "all";
  return <div className="storage-layout">
    <section className="storage-main" aria-label="Developer storage">
      <header className="list-tools">
        <h1>Developer storage</h1>
        <FilterBar value={filter} change={kind => { setFilter(kind); setDetail(undefined); }} />
        <span className="spacer" />
        <Search label="Search storage" value={query} change={value => { setQuery(value); setDetail(undefined); }} />
      </header>
      <div className="storage-head muted">{all}
        <div className="storage-cols">
          {header("name","Item")}{header("project","Project")}{header("days","Age")}<span>Status</span>{header("mb","Size")}
        </div>
      </div>
      <div className="storage-list">
        {type && <button className="storage-filter" onClick={() => setType("")}>{types[type][0]}<Icon name="xmark" size={11} /></button>}
        {visible.map(row => <div key={row.id} className={"storage-item" + (row === active ? " current" : "")}>
          {mark(row)}
          <button className="storage-cols" aria-expanded={active === row} onClick={() => setDetail(active === row ? undefined : row.id)}>
            <Title row={row} /><span className="cut">{row.project || "—"}</span>
            <span className="muted">{age(row.days)}</span><Badge row={row} />
            <b className="amount">{size(row.mb)}</b><Icon name="chevron.right" size={10} />
          </button>
        </div>)}
        {!visible.length && <div className="blank secondary">
          <b>{filtered ? "No matching items" : "No developer storage found"}</b>
          {filtered && <button className="text-action" onClick={() => {
            setType(""); setFilter("all"); setQuery("");
          }}>Show all storage</button>}
        </div>}
      </div>
      <footer className="storage-actions" aria-live="polite">
        <span className="cut secondary">{filtered ? "Only visible items can be cleaned." : "Active builds and logs stay protected."}</span>
        <span className="spacer" /><span className="secondary">{selected.length} selected</span>
        <b className="amount">{size(total(selected))}</b>
        <CleanButton items={selected} busy={busy} noun="item" submit={ids => request({ action: "cleanStorage", ids })} />
      </footer>
    </section>
    <aside className="storage-side" aria-label="Storage details and workspace health">
      {active ? <Details row={active} inventory={inventory} close={() => setDetail(undefined)} /> :
        <Health {...props} type={type} choose={setType} reviewed={reviewed} toggle={toggle} />}
    </aside>
  </div>;
}
