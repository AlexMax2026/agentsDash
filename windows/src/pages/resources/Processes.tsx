import { useMemo, useState } from "react";
import { Segments } from "../../shared/components/Controls";
import { countLabel, fixed } from "../../shared/format";
import { Icon } from "../../shared/icons";
import {
  CleanButton, Dialog, FilterBar, Owner, Search, Stack, idle, kinds, labels, matches,
  size, tone, total, useSelection, type Filter,
} from "./Common";
import { ProcessInspector, ProcessTitle } from "./ProcessInspector";
import type { Entry, ResourceActions } from "./types";

const projectKey = (agent: string, project: string) => agent + "/" + project;

function groups(rows: Entry[], key: "agent" | "project") {
  const result = new Map<string, Entry[]>();
  for (const row of rows) {
    const group = result.get(row[key]);
    if (group) group.push(row);
    else result.set(row[key], [row]);
  }
  return [...result];
}

function Totals({ rows }: { rows: Entry[] }) {
  const cpu = rows.reduce((sum, row) => sum + (row.cpu ?? 0), 0);
  return <span className="agent-totals">{countLabel(rows.length, "group")}
    {rows.every(row => row.cpu != null) && " · " + fixed(cpu, 1) + "% CPU"}<b>{size(total(rows))}</b>
  </span>;
}

export function Processes(props: ResourceActions) {
  const { snapshot, busy, request, jump } = props;
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<"status" | "agent">("status");
  const [closed, setClosed] = useState(new Set<string>());
  const [detail, setDetail] = useState(jump);
  const [review, setReview] = useState(false);
  const reviewEvent = snapshot.prefs.background && snapshot.prefs.postTask &&
    snapshot.history.find(entry => entry.title === "Post-task review");
  const rows = useMemo(() => snapshot.rows.filter(row => (filter === "all" || filter === row.kind) &&
    matches(query, row.name, row.project, row.pid, row.port, row.agent, row.session, row.tool)), [snapshot.rows, filter, query]);
  const byStatus = mode === "status";
  const statusGroups = useMemo(() => byStatus ?
    kinds.map(kind => ({ kind, items: rows.filter(row => row.kind === kind) })) : [], [rows, byStatus]);
  const agents = useMemo(() => byStatus ? [] : groups(rows, "agent").map(([agent, items]) => ({
    agent, items, projects: groups(items, "project"),
  })), [rows, byStatus]);
  const visible = useMemo(() => byStatus ? rows : rows.filter(row => !closed.has(row.agent) &&
    !closed.has(projectKey(row.agent, row.project))), [rows, closed, byStatus]);
  const { all, mark, selected } = useSelection(props.selection, snapshot.rows, visible);
  const active = visible.find(row => row.id === detail);

  function search(query: string, status: Filter) {
    setDetail(undefined);
    setClosed(new Set());
    setQuery(query);
    setFilter(status);
  }

  function toggle(key: string) {
    const next = new Set(closed);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    setClosed(next);
  }

  function entry(row: Entry) {
    const chosen = row === active;
    return <div className={"entry" + (chosen ? " current" : "")} key={row.id}>
      {mark(row)}
      <button className="resource" aria-expanded={chosen} aria-controls="side"
        onClick={() => setDetail(chosen ? undefined : row.id)}>
        <ProcessTitle row={row} />
        {byStatus ? <Stack main={<Owner agent={row.agent} />} sub={row.project || "—"} /> :
          <Stack main={<span style={{ color: tone[row.kind] }}>{labels[row.kind]}</span>} sub={row.session || "Unknown session"} />}
        <span className="process-cpu">{row.cpu == null ? "—" : fixed(row.cpu, 1) + "%"}</span>
        <span className="idle">{idle(row)}</span>
        <b className="amount">{size(row.mb)}</b><Icon name="chevron.right" size={10} />
      </button>
    </div>;
  }

  return <div className="panes">
    <section className="resources" aria-label="Processes">
      <div className="list-tools">
        <Segments label="Group resources" items={[[ "status", "By status" ], ["agent", "By agent"]]} value={mode} onChange={setMode} />
        <FilterBar value={filter} change={kind => search(query, kind)} />
        <span className="spacer" /><Search label="Search processes" value={query} change={value => search(value,filter)} />
      </div>
      <div className="columns secondary">
        <span>Resource</span><span>{byStatus ? "Agent / Project" : "Status / Session"}</span>
        <span>CPU</span><span>Idle</span><span>Memory</span>
      </div>
      <div id="groups">
        {!rows.length && <div className="blank secondary">
          <b>{snapshot.rows.length ? "No matching resources" : "No agent processes found"}</b>
          {(query || filter !== "all") && <button className="text-action" onClick={() => search("", "all")}>Show all resources</button>}
        </div>}
        {byStatus ? statusGroups.map(({ kind, items }) => {
          return items.length ? <section key={kind} aria-label={labels[kind]}>
            <div className="group-head">
              {kind === "ready" && all}
              <span className="label" style={{ color: tone[kind] }}>{labels[kind]}</span>
              <span className="secondary">{items.length}</span><span className="total">{size(total(items))}</span>
            </div>
            {items.map(entry)}
          </section> : null;
        }) : agents.map(({ agent, items, projects }) => (
          <details key={agent} open={!closed.has(agent)} className="agent-tree">
            <summary onClick={e => { e.preventDefault(); toggle(agent); }}>
              <Owner agent={agent} /><Totals rows={items} />
            </summary>
            {projects.map(([project, list]) => {
              const key = projectKey(agent, project);
              return <details key={key} open={!closed.has(key)} className="project-tree">
                <summary onClick={e => { e.preventDefault(); toggle(key); }}>
                  {project || "Unassigned"}<Totals rows={list} />
                </summary>
                {list.map(entry)}
              </details>;
            })}
          </details>
        ))}
      </div>
      <footer id="actions" aria-live="polite">
        {reviewEvent && !query && filter === "all" ?
          <button className="text-action" onClick={() => setReview(true)}>Review last task</button> :
          <span className="secondary cut">{query || filter !== "all" || !byStatus ?
            "Only visible groups can be cleaned." : "Active tasks stay protected."}</span>}
        <span className="spacer" />
        <span className="secondary">{selected.length} selected</span><b className="amount">{size(total(selected))}</b>
        <CleanButton items={selected} noun="group" busy={busy} submit={ids => request({ action: "clean", ids })} />
      </footer>
    </section>
    <ProcessInspector {...props} filter={filter} search={search} active={active} close={() => setDetail(undefined)} />
    {review && reviewEvent && <Dialog title={reviewEvent.title} close={() => setReview(false)}
      action="Show ready groups" apply={() => search("", "ready")}><p>{reviewEvent.detail}</p></Dialog>}
  </div>;
}
