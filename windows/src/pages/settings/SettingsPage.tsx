import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { CalibrationProgress } from "../../shared/components/Calibration";
import { Mark, Segments } from "../../shared/components/Controls";
import { PageActions } from "../../shared/components/PageActions";
import { Icon } from "../../shared/icons";
import { useRead } from "../../shared/read";
import type { SoftwareUpdateState } from "../../shared/softwareUpdate";
import { INTERVALS, useApp, useAutostart } from "../../shared/state";
import { Appearance } from "./Appearance";
import { LinkSettings } from "./LinkSettings";
import { SettingsNavigation } from "./SettingsNavigation";
import { SoftwareUpdate } from "./SoftwareUpdate";
import { Sources } from "./Sources";

export function SettingsPage({ updates }: { updates?: SoftwareUpdateState }) {
  const { loadComputers, view: { settingsSection: section }, updateView } = useApp();
  // No report names the computers here.
  useRead("computers", loadComputers, () => {}, 30);
  const [destination, setDestination] = useState<{ id: string } | null>(null);
  const detail = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const body = detail.current!;
    body.scrollTop = 0;
    if (!destination) return;
    const target = document.getElementById(destination.id);
    if (!target) return;
    if (target instanceof HTMLDetailsElement) target.open = true;
    target.classList.add("located");
    target.scrollIntoView({ block: "nearest" });
    const field = target.querySelector<HTMLElement>("summary, button:not(:disabled), input");
    (field ?? target).focus({ preventScroll: true });
    if (field instanceof HTMLInputElement && field.type === "text") field.select();
    return () => target.classList.remove("located");
  }, [section, destination]);

  return (
    <div className="settings-page" ref={detail}>
      <PageActions>
        <SettingsNavigation
          section={section}
          showUpdates={!!updates}
          select={(settingsSection, id) => {
            updateView({ settingsSection });
            setDestination(id ? { id } : null);
          }}
        />
      </PageActions>
      <div id="settings-content" data-section={section}>
        {section === "general" && <General updates={updates} />}
        {section === "sources" && <><Sources /><History /></>}
        {(section === "computers" || section === "data") && <LinkSettings key={section} section={section} />}
      </div>
    </div>
  );
}

function Item({ id, title, hint, children }: { id: string; title: string; hint: ReactNode; children: ReactNode }) {
  return (
    <div className="item" id={id} tabIndex={-1}>
      <div className="copy"><h3>{title}</h3><div className="hint">{hint}</div></div>
      {children}
    </div>
  );
}

function General({ updates }: { updates?: SoftwareUpdateState }) {
  const { refresh, resetView, setProblem, updateView, view: { eventFields, interval } } = useApp();
  const { on, busy, toggle } = useAutostart(setProblem);
  const software = updates && <SoftwareUpdate key="software" updates={updates} />;
  const first = !!updates?.status?.release;
  return (
    <>
      {first && software}
      <section>
        <h2>Appearance</h2>
        <Appearance />
      </section>
      <section>
        <h2>Dashboard</h2>
        <div className="group">
          <Item id="refresh" title="Refresh interval" hint="Time between activity checks.">
            <Segments
              label="Refresh interval"
              items={INTERVALS.map((seconds) => `${seconds}s`)}
              value={`${interval}s`}
              onChange={(choice) => {
                updateView({ interval: parseInt(choice) });
                refresh();
              }}
            />
          </Item>
          <Item id="fields" title="Event fields" hint="Only affects the event inspector. Recording stays the same.">
            <Segments
              label="Event fields"
              items={["Summary", "JSON"]}
              value={eventFields}
              onChange={(eventFields) => updateView({ eventFields })}
            />
          </Item>
          <Item id="reset" title="Saved views" hint="Clear filters, time ranges and page selections.">
            <button className="command" onClick={resetView}><Icon name="arrow.clockwise" />Reset view</button>
          </Item>
        </div>
      </section>
      <section>
        <h2>Startup</h2>
        <div className="group">
          <Item id="startup" title="Start with Windows" hint="Monitor from the system tray when you sign in. The window stays closed.">
            <input type="checkbox" role="switch" aria-label="Start with Windows" className="switch"
              checked={on} disabled={busy} onChange={toggle} />
          </Item>
        </div>
      </section>
      <section>
        <h2>Monitoring</h2>
        <div className="group">
          <Item id="metrics" title="System metrics" hint="CPU, GPU, memory and network.">
            <Mark tint="var(--aqua)">On</Mark>
          </Item>
        </div>
      </section>
      {!first && software}
    </>
  );
}

function History() {
  const { calibrating, calibration, hostAction, hostFatal, hostState, view: { calibrated } } = useApp();
  const collector = hostState?.collection.state ?? "starting";
  const help = hostFatal !== null ? "Restart agentsDash to calibrate." : "Check all sources and reprocess new or changed files.";
  return (
    <section>
      <h2>History</h2>
      <div className="group">
        <Item id="calibration" title="History calibration" hint={calibration ? <CalibrationProgress status={calibration} /> : help}>
          <button
            className={calibrated ? "command" : "command filled attention"}
            disabled={calibrating || hostFatal !== null || collector === "starting" || collector === "stopping"}
            onClick={() => void hostAction("calibrate")}
          >
            {calibrating ? "Calibrating…" : "Calibrate history"}
          </button>
        </Item>
        <details id="storage">
          <summary><Icon name="folder" size={18} />Local data folder<span className="spacer" /><Icon name="chevron.right" size={12} /></summary>
          <code className="selectable">%APPDATA%\agentsDash</code>
          <p className="hint">Monitoring scans logs at startup and follows changes in the system tray until you quit.
            Removing a log file keeps its indexed history.</p>
        </details>
      </div>
      <p className="after hint">agentsDash compares usage with each client’s totals daily and after calibration.</p>
    </section>
  );
}
