import { useEffect, useRef, useState, type ReactNode } from "react";
import { AgentLogo } from "../../shared/components/AgentLogo";
import { Segments } from "../../shared/components/Controls";
import { Sheet } from "../../shared/components/Sheet";
import { countLabel, minutes, shortBytes } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { agentName } from "../../shared/rules";
import type { Entry, Item, Kind, ResourceActions } from "./types";

export const kinds = ["ready", "review", "protected"] as const;
export const labels = { ready: "Ready", review: "Review", protected: "Protected" };
export const tone = { ready: "var(--aqua)", review: "var(--gold)", protected: "var(--sky)" };
export const size = (mb: number | null) => shortBytes(mb == null ? null : mb * 1e6);
export const total = (rows: Item[]) => rows.reduce((sum, row) => sum + row.mb, 0);
export const idle = (row: Entry) => row.idle == null ? "—" : row.idle ? minutes(row.idle) : "Active";
export const matches = (query: string, ...values: (string | number | null)[]) =>
  !query || values.some(value => value != null && String(value).toLowerCase().includes(query.trim().toLowerCase()));

export function Stack({ main, sub }: { main: ReactNode; sub: ReactNode }) {
  return <span className="stack">
    <span className="cut" title={typeof main === "string" ? main : undefined}>{main}</span>
    <span className="hint cut" title={typeof sub === "string" ? sub : undefined}>{sub}</span>
  </span>;
}

export function Owner({ agent }: { agent: string }) {
  return <span className="owner">
    {agent ? <AgentLogo app={agent === "Antigravity" ? "agy" : agent} size={16} /> : <Icon name="person" />}
    <span className="cut">{agent ? agentName(agent) : "Unassigned"}</span>
  </span>;
}

export function Fact({ label, children }: { label: string; children: ReactNode }) {
  return <div className="fact"><span className="secondary">{label}</span><b className="selectable">{children}</b></div>;
}

export type Filter = Kind | "all";

export function FilterBar({ value, change }: { value: Filter; change: (value: Filter) => void }) {
  return <Segments<Filter> label="Resource status" items={[["all","All"], ...kinds.map(k => [k,labels[k]] as const)]}
    value={value} onChange={change} />;
}

export function Search({ label, value, change }: { label: string; value: string; change: (value: string) => void }) {
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const search = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.key.toLowerCase() !== "k" || document.querySelector(".sheet")) return;
      event.preventDefault();
      field.current?.focus();
    };
    window.addEventListener("keydown", search);
    return () => window.removeEventListener("keydown", search);
  }, []);
  return <label className="page-search"><Icon name="magnifyingglass" />
    <input ref={field} type="search" aria-label={label} placeholder={label} value={value}
      onChange={e => change(e.target.value)}
      onKeyDown={e => {
        if (e.key === "Escape" && value) { e.preventDefault(); change(""); }
      }} />
  </label>;
}

export function useSelection<T extends Item>(selection: ResourceActions["selection"], items: T[], visible: T[], initial = true) {
  const [defaults] = useState(() => new Set(initial ? items.filter(row => row.kind === "ready").map(row => row.id) : []));
  const picked = selection.picked ?? defaults;
  // Multiple listener sockets owned by one process require a single stop request.
  const select = (rows: T[]) => [...new Map(rows.filter(r => r.kind === "ready").map(r => [r.id, r])).values()];
  const ready = select(visible);
  const selected = ready.filter(r => picked.has(r.id));
  function check(rows: T[], label: string) {
    const ids = select(rows).map(row => row.id);
    const n = ids.filter(id => picked.has(id)).length;
    return <label className="check"><input type="checkbox" aria-label={label} disabled={!ids.length}
      ref={node => { if (node) node.indeterminate = n > 0 && n < ids.length; }}
      checked={n > 0 && n === ids.length}
      onChange={e => {
        const next = new Set(picked);
        for (const id of ids) {
          if (e.currentTarget.checked) next.add(id);
          else next.delete(id);
        }
        selection.change(next);
      }} /></label>;
  }
  return {
    selected, all: check(ready,"Select all visible ready items"),
    mark: (row: T, label = row.name) => row.kind === "ready" ? check([row],"Select " + label)
      : <span className="check secondary"><Icon name={row.kind === "review" ? "info.circle" : "shield"} size={15} /></span>,
  };
}

export function Dialog({ title, close, apply, action, children }: {
  title: string; close: () => void; apply?: () => void; action?: string; children: ReactNode;
}) {
  return <Sheet className="resource-dialog digits" label={title} close={close}>
    <h2>{title}</h2>
    <div className="resource-dialog-body">{children}</div>
    <footer>
      {apply && <button className="command" autoFocus onClick={close}>Cancel</button>}
      <button className="command filled" autoFocus={!apply} onClick={() => { close(); apply?.(); }}>{action ?? "Done"}</button>
    </footer>
  </Sheet>;
}

export function CleanButton({ items, noun, busy, submit }: {
  items: Item[]; noun: "group" | "server" | "item"; busy: boolean; submit: (ids: string[]) => void;
}) {
  // Capture the confirmed snapshot, including the listener set used by a stop request.
  const [pending, setPending] = useState<{ items: Item[]; submit: typeof submit }>();
  const review = pending?.items;
  const stop = noun === "server";
  const verb = stop ? "Stop" : "Clean";
  return <>
    {items.length > 256 && <span className="hint">Select up to 256</span>}
    <button className="command filled" disabled={busy || !items.length || items.length > 256}
      onClick={() => setPending({ items, submit })}>
      {verb} selected
    </button>
    {review && <Dialog title={verb + " " + countLabel(review.length, noun) + "?"}
      action={stop ? "Stop servers" : "Clean now"} close={() => setPending(undefined)}
      apply={() => {
        const ids = review.filter(row => items.some(item => item.id === row.id)).map(row => row.id);
        if (!busy && ids.length) pending.submit(ids);
      }}>
      <p>{noun === "item" ? "Delete these generated files? Rebuilding them may take time."
        : "This will stop the listed processes and their helpers. Activity is checked again before each action."}</p>
      {review.map(row => <Fact key={row.id} label={[row.name, row.project,
        "pid" in row && row.pid ? "PID " + row.pid : "", "path" in row ? row.path : ""].filter(Boolean).join(" · ")}>
        {size(row.mb)}
      </Fact>)}
      {stop && <p>All listeners owned by these servers will close.</p>}
      <p>{size(total(review))} in use. The amount released may vary.</p>
    </Dialog>}
  </>;
}
