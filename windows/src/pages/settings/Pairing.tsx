import { useEffect, useRef, useState } from "react";
import { hostSend } from "../../shared/bridge";
import { Sheet } from "../../shared/components/Sheet";
import { timer } from "../../shared/format";
import { useApp } from "../../shared/state";
import type { LinkState } from "../../shared/types";

type Invitation = { code: string; expires: number };

/** One choice for all computers, so another pairing starts with the current one. The first pairing proposes it. */
export const sharesSteps = ({ liveWords, peers }: LinkState) => liveWords ?? !peers.length;

export function Sharing({ enabled, change, busy }: {
  enabled: boolean; change: (enabled: boolean) => void; busy: boolean;
}) {
  return (
    <div className="share-choice">
      <p>Paired computers share session titles, projects, activity, usage, costs, account details,
        limit readings, network totals, evaluation results and settings. Your log files and sign-in secrets stay here.</p>
      <label>
        <input type="checkbox" checked={enabled} disabled={busy} onChange={(event) => change(event.target.checked)} />
        {" "}Show the current step on paired computers. Prompts, replies and commands stay on the original computer.
      </label>
      <p>This choice applies to all your computers.</p>
    </div>
  );
}

function Code({ invitation, expire }: { invitation: Invitation; expire: () => void }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const interval = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(interval);
  }, []);
  const remaining = invitation.expires - now;
  useEffect(() => {
    if (remaining <= 0) expire();
  }, [remaining, expire]);
  if (remaining <= 0) return null;
  return (
    <>
      <p>Choose Enter a code on your other computer. This code works once.</p>
      <output className="pair-code selectable">{invitation.code.replaceAll("-", " ")}</output>
      <span className="hint digits">Expires in {timer(remaining + 999)}</span>
    </>
  );
}

/** Keep both the invitation and typed text out of the saved view and general error reports. */
export function Pairing({ status, mode, finish }: {
  status: LinkState; mode: "show" | "enter"; finish: (message?: string) => void;
}) {
  const { windowVisible, setProblem } = useApp();
  const [known] = useState(() => new Set(status.peers.map(peer => peer.id.join() + ":" + peer.paired)));
  // What was chosen here. Until then the current choice stands, also when another computer changes it.
  const [choice, setChoice] = useState<boolean | null>(null);
  const live = choice ?? sharesSteps(status);
  const [invitation, setInvitation] = useState<Invitation | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [text, setText] = useState("");
  const [issue, setIssue] = useState("");
  const [busy, setBusy] = useState(false);
  const [expired, setExpired] = useState(false);
  const showing = mode === "show";
  const title = showing ? expired ? "Code expired" : "Add a computer" : "Enter a code";
  const code = text.replace(/[\s-]/g, "").toUpperCase().replace(/[IL]/g, "1").replaceAll("O", "0");
  const invalid = /[^0-9A-HJKMNP-TV-Z]/.test(code);
  const hint = invalid ? "Use letters and digits, excluding U." : code.length > 32
    ? "The code is too long." : code.length + " of 32 characters";
  const newPeer = showing && status.peers.find(peer => !known.has(peer.id.join() + ":" + peer.paired));
  const active = useRef(false);
  useEffect(() => {
    if (!windowVisible) finish();
    else if (newPeer) finish(`Paired with ${newPeer.name}.`);
  }, [windowVisible, newPeer, finish]);

  useEffect(() => {
    active.current = true;
    let closed = false;
    let started = false;
    // A StrictMode mount can be discarded before it needs a real invitation.
    queueMicrotask(() => {
      if (closed || !showing || expired) return;
      started = true;
      void hostSend<Invitation>("link-show", {}).then(offered => {
        if (!closed) setInvitation(offered);
      }).catch(() => {
        if (!closed) setIssue("Could not create a code. Check your network and try again.");
      });
    });
    return () => {
      active.current = false;
      closed = true;
      if (started) void hostSend("link-cancel", {}).catch(() =>
        setProblem("Could not cancel the pairing code. It may still work until it expires."));
    };
  }, [showing, expired, attempt, setProblem]);

  async function change(enabled: boolean) {
    if (showing) {
      setBusy(true);
      try {
        await hostSend("link-live-words", { enabled });
      } catch {
        setIssue("Could not change what you share.");
        return;
      } finally {
        setBusy(false);
      }
    }
    setIssue("");
    setChoice(enabled);
  }

  async function connect() {
    setBusy(true);
    setIssue("");
    try {
      if (await hostSend("link-check", { code }) !== true) throw new Error("Invalid code");
    } catch {
      setIssue("Check the code on your other computer and try again.");
      setBusy(false);
      return;
    }
    try {
      if (!active.current) return;
      await hostSend("link-type", { code, liveWords: live });
      if (active.current) finish("Computer paired.");
    } catch {
      setIssue("Could not connect. Check your network and ask for a new code on your other computer.");
      setBusy(false);
    }
  }

  const close = () => { if (!busy) finish(); };
  return (
    <Sheet className="confirm link-sheet" label={title} close={close}>
      <b className="title">{title}</b>
      {expired ? <p>Make a new code to try again.</p> : (
        <>
          <Sharing enabled={live} change={change} busy={busy || (showing && !invitation)} />
          {showing ? invitation && (
            <Code invitation={invitation} expire={() => { setInvitation(null); setExpired(true); }} />
          ) : (
            <>
              <div className="page-search pair-code">
                <input autoFocus type="text" autoComplete="off" spellCheck={false} aria-label="Pairing code"
                  placeholder="Enter 32 characters" value={text} disabled={busy}
                  onChange={event => { setText(event.target.value); setIssue(""); }} />
              </div>
              <span className="hint" role="status">{hint}</span>
            </>
          )}
        </>
      )}
      {issue && <span className="gold" role="alert">{issue}</span>}
      <div className="head">
        <span className="spacer" />
        <button className="command" autoFocus={showing} disabled={busy} onClick={close}>
          {showing && !expired ? "Close" : "Cancel"}
        </button>
        {showing && (expired || (issue && !invitation)) && (
          <button className="command filled" onClick={() => {
            setExpired(false);
            setAttempt(value => value + 1);
            setIssue("");
          }}>New code</button>
        )}
        {!showing && <button className="command filled" disabled={busy || invalid || code.length !== 32}
          onClick={connect}>{busy ? "Connecting…" : "Connect"}</button>}
      </div>
    </Sheet>
  );
}
