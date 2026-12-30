import { useState, type ReactNode } from "react";
import { Segments, Tag } from "../../shared/components/Controls";
import { clockTime, countLabel } from "../../shared/format";
import { Icon, type IconName } from "../../shared/icons";
import { Dialog, Fact, Stack, idle, size, total } from "./Common";
import type { Prefs, ResourceActions } from "./types";

type Flag = "acOnly" | "displaySleep" | "background" | "postTask" | "browsers" | "alerts";
type Setting = "interval" | "duration" | "grace" | "commit" | "disk" | "threshold" | "idle";

function Heading({ icon, title, children }: { icon: IconName; title: string; children: ReactNode }) {
  return <header><h2><Icon name={icon} size={16} />{title}</h2>{children}</header>;
}

function Row({ label, children, reading }: { label: string; children: ReactNode; reading?: string }) {
  return <label className="ra-row"><span>{label}</span>{reading && <span className="hint">{reading}</span>}{children}</label>;
}

export function Automation({ snapshot, busy, request, navigate }: ResourceActions) {
  const [preview, setPreview] = useState(false);
  const { prefs: p, status: s, eligible, rows, diskFree } = snapshot;
  const candidates = rows.filter(row => eligible.includes(row.id));
  const ready = total(rows.filter(row => row.kind === "ready"));
  const enabled = p.background && p.browsers;
  const timer = p.wake === "timer";
  const off = p.wake === "off";
  const power = s.plugged == null ? "Power unknown" : s.plugged ? "Plugged in" : "On battery";
  const sleep = s.awake ? p.displaySleep ? "Display can sleep" : "Display stays on" : "System sleep allowed";
  const working = s.working ? countLabel(s.working, "agent") + " working" : "No agents working";

  function configure(patch: Partial<Prefs>, restart = false) {
    if (!busy) request({ action: "configure", prefs: { ...p, ...patch }, restart });
  }
  function toggle(key: Flag, label: string, disabled = false) {
    return <input type="checkbox" role="switch" aria-label={label} checked={p[key]} disabled={busy || disabled}
      onChange={e => configure({ [key]: e.target.checked })} />;
  }
  function choice(key: Setting, label: string, values: number[], unit: string, disabled = false) {
    return <select aria-label={label} value={p[key]} disabled={busy || disabled}
      onChange={e => configure({ [key]: Number(e.target.value) })}>
      {values.map(n => <option key={n} value={n}>{n}{unit}</option>)}
    </select>;
  }

  return <div className="ra-pane">
    <div className="ra-column">
      <section>
        <Heading icon="desktopcomputer" title="Keep awake">
          <fieldset disabled={busy}>
            <Segments<Prefs["wake"]> label="Keep awake mode" value={p.wake} onChange={wake => configure({ wake })}
              items={[["auto","Auto"],["until","Until done"],["timer","Timer"],["off","Off"]]} />
          </fieldset>
        </Heading>
        <div className="ra-state" role="status">
          <span className={"ra-symbol " + (s.awake ? "aqua" : "secondary")}>
            <Icon name={s.awake ? "waveform.path.ecg" : "pause.circle.fill"} size={24} />
          </span>
          <Stack main={<b>{s.wakeLabel}</b>} sub={working + " · " + power + " · " + sleep} />
        </div>
        {timer && <div className="ra-preview">
          <span className="hint">{s.remaining} min remaining</span>
          <button className="text-action" disabled={busy} onClick={() => configure({}, true)}>Restart timer</button>
        </div>}
        <Row label="Only when plugged in">{toggle("acOnly", "Only when plugged in", off)}</Row>
        <Row label="Allow display sleep">{toggle("displaySleep", "Allow display sleep", off)}</Row>
        {timer ? <Row label="Timer duration">{choice("duration", "Timer duration", [30,60,120], " min")}</Row> :
          <Row label="Release after the last task">
            {p.wake === "until" ? <b>Immediately</b> : choice("grace", "Release delay", [0,2,5,10,15], " min", off)}
          </Row>}
      </section>
      <section>
        <Heading icon="waveform.path.ecg" title="Resource alerts">{toggle("alerts", "Resource alerts")}</Heading>
        <Row label="Free disk space below" reading={diskFree == null ? "Unknown" : size(diskFree) + " free"}>
          {choice("disk", "Minimum free disk space", [20,40,50,60,80,100], " GB", !p.alerts)}
        </Row>
        <Row label="Committed memory at" reading={s.commit == null ? "Unknown" : s.commit + "% committed"}>
          {choice("commit", "Committed memory threshold", [70,80,85,90,95], "%", !p.alerts)}
        </Row>
        <Row label="Ready groups above" reading={size(ready) + " ready"}>
          {choice("threshold", "Memory in ready groups", [1,2,4,8,16], " GB", !p.alerts)}
        </Row>
        <div className="ra-alerts" role="status">
          {s.alerts.length ? s.alerts.map(alert => <p className="gold" key={alert}>{alert}</p>) :
            <Tag tint={p.alerts ? "var(--aqua)" : "var(--secondary-ink)"}>{p.alerts ? "No alerts" : "Alerts off"}</Tag>}
        </div>
      </section>
    </div>
    <div className="ra-column">
      <section>
        <Heading icon="clock" title="Background checks">{toggle("background", "Background checks")}</Heading>
        <Row label="Scan every">{choice("interval", "Scan interval", [5,10,15,30,60], " min", !p.background)}</Row>
        <Row label="Check after each task">{toggle("postTask", "Check after each task", !p.background)}</Row>
        <div className="ra-review">
          <span className="hint">
            {p.background ? p.postTask ? "Review processes left behind when a task finishes." :
              "Scheduled scans continue between tasks." : "Manual scans remain available."}
            {s.lastCheck > 0 && " Last check at " + clockTime(s.lastCheck * 1000) + "."}
          </span>
          {p.background && p.postTask && <button className="text-action" onClick={() => navigate("Processes")}>
            Review processes <Icon name="arrow.up.right" size={12} />
          </button>}
        </div>
      </section>
      <section>
        <Heading icon="shield" title="Automatic cleanup">
          <Tag tint={candidates.length ? "var(--aqua)" : "var(--secondary-ink)"}>
            {candidates.length ? countLabel(candidates.length,"group") + " eligible" : enabled ? "None eligible" : "Off"}
          </Tag>
        </Heading>
        <Row label="Minimum idle time">{choice("idle", "Minimum idle time", [15,30,60,120], " min", !p.background)}</Row>
        <Row label="Close leftover headless browsers">
          {toggle("browsers", "Close leftover headless browsers", !p.background)}
        </Row>
        <div className="ra-review">
          <Stack main={<b>{size(total(candidates))} in eligible groups</b>} sub="Activity is rechecked before each cleanup." />
          <button className="command" onClick={() => setPreview(true)}>Preview cleanup</button>
        </div>
        <p className="ra-safe hint"><Icon name="shield" size={15} />
          Active tests, unverified processes, protected services and session logs stay untouched.
        </p>
      </section>
    </div>
    {preview && <Dialog title="Automatic cleanup preview" close={() => setPreview(false)}>
      <p>{enabled ? "At the last scan, these browsers met the idle threshold of " + p.idle + " minutes." :
        "Automatic cleanup is off. Turn on background checks and browser cleanup to include eligible browsers."}</p>
      {enabled && !candidates.length && <p>No groups are eligible.</p>}
      {candidates.map(row => <Fact key={row.id} label={row.name + " · PID " + row.pid}>
        {idle(row)} idle · {size(row.mb)}
      </Fact>)}
      <p>Opening this preview does not close any processes.</p>
    </Dialog>}
  </div>;
}
