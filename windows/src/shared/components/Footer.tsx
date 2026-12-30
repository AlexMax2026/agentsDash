import type { ReactNode } from "react";
import { HERE, othersOf, SHARED } from "../computers";
import { ago, clockTime, shortBytes } from "../format";
import { Icon } from "../icons";
import { useFitting } from "../size";
import { useApp } from "../state";
import type { Scope } from "../types";
import { CalibrationProgress } from "./Calibration";
import { CollectorBadge, CollectorControl } from "./Collector";

export function Footer() {
  const {
    calibration,
    cancelExport,
    exporting,
    footerSummary,
    hostFatal,
    hostState,
    openCapture,
    page,
    paused,
    refresh,
    refreshIssue,
    setPaused,
    updatedAt,
    view,
  } = useApp();
  // Keep progress in the footer when the user leaves the calibration section.
  const shown =
    (page === "settings" && view.settingsSection === "sources") ||
    (page === "history" && !(view.historyExplored && view.historySource === "Activity"));
  // Without a time there is nothing on screen that a failed refresh could keep.
  const issue = updatedAt !== null && refreshIssue && (
    <span className="label gold" title={refreshIssue}>
      <Icon name="exclamationmark.triangle.fill" size={16} />
      Could not refresh
    </span>
  );
  return (
    <footer className="footer">
      <CollectorBadge />
      {paused && (
        <span className="label gold" title="Automatic refresh is paused. Collector controls remain available.">
          <Icon name="pause.circle.fill" size={14} />
          View paused
        </span>
      )}
      {calibration && !shown ? (
        <>
          <CalibrationProgress status={calibration} compact />
          {issue}
          <span className="spacer" />
        </>
      ) : (
        <LastRead time={updatedAt} label={page === "resources" ? "Scanned" : "Updated"}
          summary={footerSummary} refresh={refresh} issue={issue} />
      )}
      {exporting && (
        <span className="exporting">
          <span className="spinner" />
          <span className="hint digits">{exporting.bytes ? shortBytes(exporting.bytes) : "Finding requests…"}</span>
          <button className="command" onClick={cancelExport}>Cancel export</button>
        </span>
      )}
      {!hostFatal && !paused && (
        <ComputerLabel />
      )}
      <button className="command" onClick={() => openCapture("Capture")}>
        {hostState?.gateway?.config.dev ? "Dev" : "Standard"}
      </button>
      <button
        className="command"
        title="Pause or resume automatic refresh. Collection and approval deadlines continue."
        onClick={() => {
          setPaused(!paused);
          if (paused) refresh();
        }}
      >
        {paused ? "Resume view" : "Pause view"}
      </button>
      <span className="hairline vertical" />
      <CollectorControl />
    </footer>
  );
}

/** Up to when the numbers are complete, in the words of the core. */
function ScopeLabel({ scope }: { scope: Scope }) {
  const totals = scope.notes.filter(({ place }) => place === "total").map(({ text }) => text).join("\n");
  return (
    <>
      {totals && (
        <span className="label gold" role="img" tabIndex={0} title={totals} aria-label={totals}>
          <Icon name="exclamationmark.triangle.fill" size={14} />
        </span>
      )}
      <span className={`label computer-label ${scope.state === "behind" ? "gold" : "secondary"}`} title={scope.tip}>
        <Icon name="desktopcomputer" size={15} weight={1.3} />
        <span className="cut">{scope.label}</span>
      </span>
    </>
  );
}

/** The other computer and how far its history is here. Of several, the one that waits longest. */
function ComputerLabel() {
  const { computers, filters, hostState, page, scope } = useApp();
  if (scope) return <ScopeLabel scope={scope} />;
  const icon = <Icon name="desktopcomputer" size={15} weight={1.3} />;
  const shared = page === "monitor" || SHARED.includes(page);
  const selected = ["sessions", "model", "history"].includes(page) ? filters.computer : "";
  const peers = shared ? othersOf(computers).filter(({ id }) => !selected || (selected !== HERE && selected === id)) : [];
  const peer = peers.find(p => p.state === "incomplete") ??
    peers.filter(p => p.state === "behind").sort((a, b) => (a.updated ?? 0) - (b.updated ?? 0))[0] ?? peers[0];
  if (!peer) {
    const name = hostState?.connection?.name;
    return name ? <span className="label computer-label secondary" title={name}>{icon}<span className="cut">{name}</span></span> : null;
  }
  const current = peer.state === "current";
  const when = peer.updated === null ? "" : ago(Date.now() - peer.updated);
  const through = peer.state === "behind" && when;
  const short = current ? "up to date" : through ? `through ${when}` : "incomplete";
  const tip = current ? "has shared its latest history." : through
    ? `last shared its history ${when}. You can still use the saved copy.` : "has not finished sharing its history.";
  return (
    <span className={`label computer-label ${current ? "secondary" : "gold"}`} title={`${peer.name} ${tip}`}>
      {/* A long name gives way, never the time. */}
      {icon}<span><span className="cut">{peer.name}</span><span>{" " + short}</span></span>
    </span>
  );
}

/** When the numbers on screen were read. The text gives way first in a narrow window, then the time. */
function LastRead({ time, label, summary, refresh, issue }: {
  time: number | null;
  label: string;
  summary: string[];
  refresh: () => void;
  issue: ReactNode;
}) {
  const texts = summary.filter(Boolean);
  const [row, fitting] = useFitting<HTMLSpanElement>(texts.length + 1, `${time} ${Boolean(issue)} ${texts.join()}`);
  const text = texts[texts.length + 1 - fitting];
  return (
    <span className="last-read secondary" ref={row}>
      {time !== null && fitting > 0 && (
        <button className="label digits" title="Refresh now  Ctrl+R" onClick={refresh}>
          <Icon name="arrow.clockwise" size={14} weight={1.3} />
          {label} {clockTime(time)}
        </button>
      )}
      {text && <span className="summary">{text}</span>}
      {issue}
    </span>
  );
}
