import { useState } from "react";
import { countLabel } from "../format";
import { Icon } from "../icons";
import { useApp } from "../state";
import type { LinkQuestion, ScopeNote } from "../types";

export function LostEvents({ count }: { count: number | null | undefined }) {
  if (!count) return null;
  return (
    <div className="banner">
      <span className="label gold">
        <Icon name="exclamationmark.triangle.fill" size={16} />
        {countLabel(count, "event")} could not be read
      </span>
      <span className="cut">
        The numbers here miss them. agentsDash repairs them on its own when it finds them again
      </span>
    </div>
  );
}

function QuestionBanner({ question }: { question: LinkQuestion }) {
  const { hostAction } = useApp();
  const [busy, setBusy] = useState(false);
  async function answer(action: string) {
    setBusy(true);
    await hostAction("link-answer", { id: question.id, action });
    setBusy(false);
  }
  return (
    <div className="banner link-question" role="alert">
      <div>
        <b className="gold">{question.title}</b>
        {question.detail && <p>{question.detail}</p>}
      </div>
      {question.actions.map(({ id, label }) =>
        <button className="command" key={id} disabled={busy} onClick={() => answer(id)}>{label}</button>
      )}
    </div>
  );
}

/** What the core says about the history on this page. Its other sentences are in the footer. */
function NoteBanner({ note: { place, settings, text } }: { note: ScopeNote }) {
  const { updateView } = useApp();
  const damaged = place === "page";
  return (
    <div className={damaged ? "banner" : "banner hint"}>
      <span className={damaged ? "label gold" : "label"}>
        <Icon name={damaged ? "exclamationmark.triangle.fill" : "info.circle"} size={damaged ? 16 : 14} />
      </span>
      <span className={damaged ? "cut gold selectable" : "cut selectable"} title={text}>{text}</span>
      <span className="spacer" />
      {settings && (
        <button className="command" onClick={() => updateView({ page: "settings", settingsSection: settings })}>
          Open Settings
        </button>
      )}
    </div>
  );
}

export function TopBanners() {
  const { hostState, hostFatal, lostEvents, page, scope } = useApp();
  const notes = scope?.notes.filter(({ place }) => place === "page" || place === "list");
  const questions = hostState?.questions ?? hostState?.connection?.questions;
  return (
    <>
      {hostFatal && (
        <div className="banner">
          <span className="label gold">
            <Icon name="exclamationmark.triangle.fill" size={16} />
            Monitoring stopped
          </span>
          <span className="cut">{hostFatal}</span>
        </div>
      )}
      {questions?.map(question => <QuestionBanner key={question.id} question={question} />)}
      {notes?.map((note) => <NoteBanner key={note.computer + note.text} note={note} />)}
      {!scope && !["usage", "network", "resources", "settings"].includes(page) && <LostEvents count={lostEvents} />}
    </>
  );
}

export function BottomHintBanner() {
  const { hostState, sources, page } = useApp();
  const show =
    hostState?.collection.state === "paused" &&
    sources.length > 0 &&
    sources.every((s) => s.files === 0) &&
    page !== "network" && page !== "resources";

  if (!show) return null;
  return (
    <div className="banner hint">
      <Icon name="info.circle" size={14} />
      <span className="cut">
        Start the collector to index Codex, Claude Code and Antigravity logs locally. Collection
        continues in the system tray when you close the window.
      </span>
    </div>
  );
}
