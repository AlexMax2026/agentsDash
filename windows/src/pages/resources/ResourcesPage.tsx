import { PageActions } from "../../shared/components/PageActions";
import { memo, useEffect, useState } from "react";
import "../../styles/resources.css";
import { desktopQueries, useResources, type ResourceQueries } from "./queries";
import { clockTime } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { useApp } from "../../shared/state";
import { Automation } from "./Automation";
import { Dialog } from "./Common";
import { Ports } from "./Ports";
import { Processes } from "./Processes";
import { Storage } from "./Storage";
import type { ResourceTab } from "./types";

const tabs: ResourceTab[] = ["Processes", "Storage", "Ports", "Automation"];

export function ResourcesPage({ queries = desktopQueries }: { queries?: ResourceQueries }) {
  const { view, updateView, reportFooter, resourceRefresh, windowVisible, windowFocused, paused } = useApp();
  const tab = view.resourceTab;
  const data = useResources(queries, tab, windowVisible && windowFocused, paused, resourceRefresh);
  const { updated, issue } = data;
  useEffect(() => {
    if (updated == null && !issue) return;
    const read = updated === undefined ? {} : { updated };
    // A cache hit can arrive in the same commit as the shell's navigation reset.
    let current = true;
    queueMicrotask(() => { if (current) reportFooter({ ...read, issue, summary: "" }); });
    return () => { current = false; };
  }, [reportFooter, updated, issue]);
  return <ResourceContent tab={tab} updateView={updateView} snapshot={data.snapshot} inventory={data.inventory}
    busy={data.busy} request={data.request} issue={issue} />;
}

// Host activity updates the shared app context frequently. Only redraw these lists for relevant changes.
const ResourceContent = memo(function ResourceContent({ tab, updateView, snapshot, inventory, busy, request, issue }: {
  tab: ResourceTab;
  updateView: (patch: { resourceTab: ResourceTab }) => void;
} & Pick<ReturnType<typeof useResources>, "snapshot" | "inventory" | "busy" | "request" | "issue">) {
  const [history, setHistory] = useState(false);
  const [jump, setJump] = useState<string>();
  const [picks, setPicks] = useState<Partial<Record<ResourceTab, Set<string>>>>({});
  const selection = {
    picked: picks[tab],
    change: (picked: Set<string>) => setPicks(prev => ({ ...prev, [tab]: picked })),
  };
  function navigate(resourceTab: ResourceTab, id?: string) {
    setJump(id);
    updateView({ resourceTab });
  }
  const selected = tab === "Storage" && inventory ? inventory : snapshot;
  const warnings = selected?.warnings.join(" · ");
  const scan = () => request({ action: tab === "Storage" && snapshot ? "storage" : "scan" });
  const shared = snapshot && { snapshot, busy, request, navigate, jump, selection };
  return <div className="optimize-page">
    <div className="workspace digits">
      <PageActions>
        <div id="resource-tabs" className="segments" role="tablist" aria-label="Resource">
          {tabs.map((name,index) => <button key={name} id={"tab-" + name} role="tab"
            aria-selected={tab === name} aria-controls="resource-content" tabIndex={tab === name ? 0 : -1}
            onClick={() => navigate(name)}
            onKeyDown={e => {
              const direction = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
              if (!direction) return;
              e.preventDefault();
              const next = tabs[(index + tabs.length + direction) % tabs.length];
              navigate(next);
              document.getElementById("tab-" + next)?.focus();
            }}>
            {name}
            {name === "Automation" && !!snapshot?.status.alerts.length &&
              <span className="badge" title={snapshot.status.alerts.join("\n")}>{snapshot.status.alerts.length}</span>}
          </button>)}
        </div>
        <span className="spacer" />
        <button className="command" disabled={!snapshot} onClick={() => setHistory(true)}><Icon name="clock" />History</button>
        <button className="command" disabled={busy} title={snapshot && tab !== "Storage" ? "Scanned " + clockTime(snapshot.scanned * 1000) : undefined} onClick={scan}>
          {busy ? <><span className="spinner" />Scanning…</> : <><Icon name="arrow.clockwise" />Scan now</>}
        </button>
      </PageActions>
      {(issue || warnings || selected?.message) && <div className="resource-notice" role="status">
        {issue && <div className="gold">{issue}</div>}
        {warnings && <div className="gold">{warnings}</div>}
        {selected?.message && <div>{selected.message}</div>}
      </div>}
      <div className="resource-tab" role="tabpanel" id="resource-content" aria-labelledby={"tab-" + tab}>
        {!shared ? <div className="blank secondary">{busy ? "Reading resources…" : "No scan available"}</div> :
          tab === "Processes" ? <Processes {...shared} /> :
          tab === "Ports" ? <Ports {...shared} /> :
          tab === "Storage" ? inventory ? <Storage {...shared} inventory={inventory} /> :
            <div className="blank secondary">{busy ? "Reading storage…" : "No storage scan available"}</div> :
          <Automation {...shared} />}
      </div>
      {history && snapshot && <Dialog title="Cleanup history" close={() => setHistory(false)}>
        {!snapshot.history.length && <p>No cleanup activity recorded.</p>}
        {snapshot.history.map((entry,i) => <div className="history-entry" key={i}>
          <b>{entry.title}</b><span className="hint">{new Date(entry.time * 1000).toLocaleString()}</span>
          <p>{entry.detail}</p>
        </div>)}
      </Dialog>}
    </div>
  </div>;
});
