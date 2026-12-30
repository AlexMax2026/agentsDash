import { useState, type ReactNode } from "react";
import { allowConnections, chooseBackupPath, dispatch, hostSend } from "../../shared/bridge";
import { Mark } from "../../shared/components/Controls";
import { Sheet } from "../../shared/components/Sheet";
import { syncTime } from "../../shared/computers";
import { countLabel, shortBytes, stamp } from "../../shared/format";
import { useRead } from "../../shared/read";
import { useApp } from "../../shared/state";
import type { HistoryStatus, LinkPeer, LinkState } from "../../shared/types";
import { Pairing, sharesSteps, Sharing } from "./Pairing";

type Contact = { began: number; ended: number; result: string; rowsIn: number; rowsOut: number };

function contactNote(result: string) {
  switch (result) {
    case "equal": return "The two copies match.";
    case "offline": return "No reply. Your saved history is still available.";
    case "progress": return "Transfer in progress.";
    default: return result;
  }
}

function Row({ title, note, children }: { title: string; note: ReactNode; children?: ReactNode }) {
  return (
    <div className="item">
      <div className="copy"><h3>{title}</h3><div className="hint">{note}</div></div>
      {children && <div className="link-actions">{children}</div>}
    </div>
  );
}

function PeerStatus({ peer, latest }: { peer: LinkPeer; latest?: Contact }) {
  if (peer.problem) return <span className="gold">{peer.problem}</span>;
  if (peer.progress && peer.progress.total > 0) {
    const { received, total } = peer.progress;
    return (
      <>Receiving {shortBytes(received)} of {shortBytes(total)}. Its numbers join when the transfer finishes.
        <progress aria-label={`Transfer from ${peer.name}`} value={received} max={total} /></>
    );
  }
  const time = peer.received === null ? "" : `Last received ${syncTime(peer.received)}. `;
  return time + (latest ? contactNote(latest.result) : time ? "" : "Waiting for the first transfer.");
}

type Known = HistoryStatus["computers"][number];
const bookId = (peer: LinkPeer) => peer.book.map(byte => byte.toString(16).padStart(2, "0")).join("");

function HistoryNote({ computer, busy, act }: { computer: Known; busy: boolean; act: (id: string) => void }) {
  return (
    <>
      {computer.text}
      {computer.notices.map(({ text, action }) => (
        <span className="history-notice gold" key={text}>
          {text}
          {/* Another edition of the core can offer what this app cannot do. */}
          {action && ACTIONS.includes(action.id) && (
            <button className="command" disabled={busy} onClick={() => act(action.id)}>{action.label}</button>
          )}
        </span>
      ))}
    </>
  );
}
const ACTIONS = ["remove", "enter", "add", "firewall"];

function Peer({ peer, busy, note, sync, remove }: {
  peer: LinkPeer; busy: boolean; note?: ReactNode; sync: () => void; remove: () => void;
}) {
  const [open, setOpen] = useState(false);
  const { answer, issue } = useRead(`contacts-${peer.id}-${peer.received}-${peer.problem}`,
    () => hostSend<Contact[]>("link-contacts", { id: peer.id }), () => {}, 30);
  return (
    <>
      <Row title={peer.name} note={note ?? <PeerStatus peer={peer} latest={answer?.[0]} />}>
        <button className="command" disabled={busy} onClick={sync}>Sync now</button>
        <button className="command" disabled={busy} onClick={remove}>Remove…</button>
      </Row>
      <details onToggle={event => setOpen(event.currentTarget.open)}>
        <summary>Contact history</summary>
        {open && (
          <div className="contacts hint selectable">
            {issue && <p className="gold" role="alert">{issue}</p>}
            {answer?.length === 0 && <p>No contacts yet.</p>}
            {!answer && !issue && <p>Checking contact history…</p>}
            {answer?.map(({ began, ended, result, rowsIn, rowsOut }, i) => (
              <p key={`${began}-${ended}-${i}`}>{stamp(ended)} · {contactNote(result)}
                {" "}Sent {countLabel(rowsOut, "record")} and received {countLabel(rowsIn, "record")}.</p>
            ))}
          </div>
        )}
      </details>
    </>
  );
}

type Change = { kind: "remove"; peer: LinkPeer }
  | { kind: "restore"; time: number } | { kind: "take"; path: string };

function ConfirmChange({ change, close, submit, busy, issue }: {
  change: Change; close: () => void; busy: boolean; issue: string;
  submit: (op: string, data: object, note: string) => void;
}) {
  const [discard, setDiscard] = useState(false);
  let title: string;
  let body: ReactNode;
  let action: string;
  let confirm: () => void;
  switch (change.kind) {
    case "remove":
      title = `Remove ${change.peer.name}?`;
      action = "Remove";
      body = (
        <>
          <p>This disconnects it from all your computers. Its history stays here. It can only come back with a new code.</p>
          <label><input type="checkbox" checked={discard} disabled={busy}
            onChange={event => setDiscard(event.target.checked)} /> Also delete its history here</label>
        </>
      );
      confirm = () => submit("link-remove", { id: change.peer.id, discard },
        discard ? "Removed. Local copy deleted." : "Removed. Local history kept.");
      break;
    case "restore":
      title = `Go back to ${stamp(change.time)}?`;
      action = "Go back";
      body = <p>Changes from this backup will reach all your computers. Only records still available in the backup can be restored.</p>;
      confirm = () => submit("link-backup", { action: "restore", time: change.time }, "Restored available records.");
      break;
    case "take":
      title = "Take over a backup";
      action = "Take over";
      body = <><p className="selectable">{change.path}</p><p>The saved history will become the local history.</p></>;
      confirm = () => submit("link-backup", { action: "take", path: change.path }, "Backup taken over.");
  }
  const danger = change.kind === "remove" || change.kind === "restore";
  return (
    <Sheet className="confirm link-sheet" label={title} close={() => { if (!busy) close(); }}>
      <b className="title">{title}</b>
      {body}
      {issue && <span className="gold" role="alert">{issue}</span>}
      <div className="head">
        <span className="spacer" />
        <button className="command" autoFocus disabled={busy} onClick={close}>Cancel</button>
        <button className={danger ? "command gold" : "command filled"} disabled={busy} onClick={confirm}>
          {busy ? "Working…" : action}
        </button>
      </div>
    </Sheet>
  );
}

function Backups({ backup, busy, submit, ask }: {
  backup: LinkState["backup"]; busy: boolean; ask: (change: Change) => void;
  submit: (op: string, data: object, note: string) => void;
}) {
  const { setProblem } = useApp();
  const [latest, ...earlier] = [...backup.times].sort((a, b) => b - a);
  async function choose(folder: boolean) {
    try {
      const path = await chooseBackupPath(folder);
      if (!path) return;
      if (folder) submit("link-backup", { action: "folder", path }, "Backup location updated.");
      else ask({ kind: "take", path });
    } catch (error) {
      setProblem(String(error));
    }
  }
  const restore = (time: number) => (
    <button className="command" disabled={busy} onClick={() => ask({ kind: "restore", time })}>Go back to…</button>
  );
  if (!backup.available) return (
    <div className="group">
      <Row title="No local history" note="Choose a backup to restore local history. Your other computers can send newer changes after pairing.">
        <button className="command filled" disabled={busy} onClick={() => choose(false)}>Take over a backup…</button>
      </Row>
    </div>
  );
  return (
    <div className="group">
      {backup.problem && <p role="alert" className="gold">{backup.problem}</p>}
      <Row title="Backup location" note={backup.folder ? <span className="selectable">{backup.folder}</span>
        : "In the app’s data folder. If you lose that folder or disk, you lose this backup too."}>
        <button className="command" disabled={busy} onClick={() => choose(true)}>Choose folder…</button>
      </Row>
      <Row title={latest === undefined ? "No completed backup" : stamp(latest)}
        note={latest === undefined ? "" : "Most recent completed backup"}>
        <button className="command" disabled={busy}
          onClick={() => submit("link-backup", { action: "save" }, "Backup complete.")}>Back up now</button>
        {latest !== undefined && restore(latest)}
      </Row>
      {earlier.length > 0 && (
        <details>
          <summary>Earlier backups</summary>
          {earlier.map(time => <div className="item" key={time}><span className="copy">{stamp(time)}</span>{restore(time)}</div>)}
        </details>
      )}
    </div>
  );
}

function Summary({ status, message, history }: { status: LinkState; message: string; history?: HistoryStatus }) {
  const transfer = status.peers.find(p => p.progress);
  const behind = status.peers.find(p => p.problem);
  const summary = !status.backup.available ? "No local history"
    : history ? history.summary
    : behind ? `${behind.name} · ${behind.problem}`
    : transfer?.progress ? `${transfer.name} · ${shortBytes(transfer.progress.received)} of ${shortBytes(transfer.progress.total)}`
    : status.peers.length ? countLabel(status.peers.length, "paired computer") : "Local only";
  return (
    <div role="status" className="link-summary">
      <Mark tint={behind || !status.backup.available ? "var(--gold)" : "var(--aqua)"}>
        {message || summary}
      </Mark>
    </div>
  );
}

export function LinkSettings({ section }: { section: "computers" | "data" }) {
  const { hostState } = useApp();
  const [revision, refresh] = useState(0);
  const [change, setChange] = useState<Change | null>(null);
  const [mode, setMode] = useState<"show" | "enter" | null>(null);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState("");
  const [message, setMessage] = useState("");
  const data = section === "data";
  const connection = hostState?.connection;
  // Ignore unrelated collector events. A new connection snapshot invalidates older reads.
  const snapshot = JSON.stringify(connection);
  const { answer: status, issue: readError } = useRead(`link-${revision}-${snapshot}`,
    () => hostSend<LinkState>("link-statements", {}), () => {}, 30);
  const { answer: known } = useRead(`history-${revision}-${snapshot}`,
    async (): Promise<{ history?: HistoryStatus }> => data ? {} : dispatch(["computers"]), () => {}, 30);
  const history = known?.history;
  const ask = (next: Change | null) => { setIssue(""); setChange(next); };
  function finish(note = "") {
    setMessage(note);
    ask(null);
    setMode(null);
    refresh(value => value + 1);
  }
  const submit = (op: string, payload: object, note: string) =>
    attempt(async () => { await hostSend(op, payload); return note; });
  async function attempt(change: () => Promise<string>) {
    setBusy(true);
    setIssue("");
    try {
      finish(await change());
    } catch (error) {
      setIssue(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }
  const alone = !status?.peers.length;
  // A removed computer keeps its history here, and says so.
  const unpaired = history?.computers.filter(c => !c.here && !status?.peers.some(peer => bookId(peer) === c.id)) ?? [];
  function noteOf(computer?: Known, peer?: LinkPeer) {
    if (!computer) return undefined;
    const act = (id: string) => {
      if (id === "remove" && peer) ask({ kind: "remove", peer });
      else if (id === "enter") setMode("enter");
      else if (id === "add") setMode("show");
      else if (id === "firewall") void attempt(async () => await allowConnections()
        ? "Windows Firewall now lets your other computers connect." : "Windows Firewall was not changed.");
    };
    return <>{computer.here && "Local · "}<HistoryNote computer={computer} busy={busy} act={act} /></>;
  }
  const title = data ? status && !status.backup.available ? "History" : "Daily backup" : "Computers";
  return (
    <>
      <section className="link-settings" id={data ? "backup" : "link"} tabIndex={-1}>
        <h2>{title}<span className="spacer" /><button className="command" disabled={busy} onClick={() => finish()}>Refresh</button>
        </h2>
        {(readError || connection?.problem) && <p className="gold" role="alert">{readError || connection?.problem}</p>}
        {!status && !readError && <p className="hint" role="status">Loading…</p>}
        {status && (data ? <Backups backup={status.backup} busy={busy} submit={submit} ask={ask} /> : (
          <div className="group">
            <Row title={status.name} note={noteOf(history?.computers.find(c => c.here)) ?? "Local"} />
            {status.peers.map(peer => (
              <Peer key={peer.id.join()} peer={peer} busy={busy}
                note={noteOf(history?.computers.find(c => c.id === bookId(peer)), peer)}
                sync={() => submit("link-sync", {}, "Sync requested.")}
                remove={() => ask({ kind: "remove", peer })} />
            ))}
            {unpaired.map(computer => <Row key={computer.id} title={computer.name} note={noteOf(computer)} />)}
            <Row title={alone ? "Add your other computer" : "Add another computer"}
              note={alone ? "Open Settings › Computers on both devices. Use the same local network or Tailscale. Windows may ask for permission to receive connections."
                : "Use a code once, within 10 minutes."}>
              <button className={alone ? "command filled" : "command"} disabled={busy} onClick={() => setMode("show")}>
                {alone ? "Add a computer" : "Show a code"}
              </button>
              <button className="command" disabled={busy} onClick={() => setMode("enter")}>Enter a code</button>
            </Row>
          </div>
        ))}
      </section>
      {status && !data && (
        <section className="link-settings">
          <h2>What you share</h2>
          <div className="group"><div className="item">
            <Sharing enabled={sharesSteps(status)} busy={busy} change={enabled => submit("link-live-words", { enabled }, "")} />
          </div></div>
        </section>
      )}
      {issue && !change && <p role="alert" className="gold">{issue}</p>}
      {status && <Summary status={status} message={message} history={history} />}
      {change && status && <ConfirmChange change={change} close={() => ask(null)}
        submit={submit} busy={busy} issue={issue} />}
      {mode && status && <Pairing status={status} mode={mode} finish={finish} />}
    </>
  );
}
