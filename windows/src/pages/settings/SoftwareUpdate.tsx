import { useLayoutEffect, useRef, useState } from "react";
import { repository } from "../../shared/annual";
import { openExternal } from "../../shared/bridge";
import { shortBytes } from "../../shared/format";
import { Icon } from "../../shared/icons";
import type { SoftwareUpdateState, UpdateStatus } from "../../shared/softwareUpdate";

const mark = new URL("../../../src-tauri/icons/32x32.png", import.meta.url).href;

function summary(status: UpdateStatus) {
  if (status.release && status.ignored) {
    return `Version ${status.release.version} ignored.` + (status.daily ? " You’ll be notified about the next release." : "");
  }
  if (status.release) return status.release.notes;
  if (status.failed) return null;
  if (status.checkedAt == null) return "No update checks yet.";
  const checked = new Date(status.checkedAt * 1000);
  if (Date.now() - checked.getTime() < 60_000) return "You’re up to date. Checked just now.";
  return "Last checked " + checked.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) + ".";
}

export function SoftwareUpdate({ updates }: { updates: SoftwareUpdateState }) {
  const { status, busy, available, error, run } = updates;
  const [linkError, setLinkError] = useState<string>();
  const release = status?.release;
  const checking = busy === "auto" || busy === "check";
  const pending = available && !checking ? release : null;
  const version = pending?.version;
  const notes = pending?.notesUrl === `${repository}/releases/tag/v${version}` && pending.notesUrl;
  const download = pending?.downloadUrl === `${repository}/releases/download/v${version}/agentsDash_${version}_x64-setup.exe`
    && pending.downloadUrl;
  const group = useRef<HTMLDivElement>(null);
  const manual = useRef(false);
  useLayoutEffect(() => {
    if (busy || !manual.current) return;
    manual.current = false;
    // A newly discovered version moves this section above Appearance.
    if (release) group.current?.scrollIntoView({ block: "nearest" });
  }, [busy, release]);

  async function open(url: string) {
    setLinkError(undefined);
    try {
      await openExternal(url);
    } catch {
      setLinkError(release?.version);
    }
  }

  return (
    <section>
      <h2>Software Update</h2>
      <div className="group" id="software-update" ref={group}>
        <div className="item" id="app-version" tabIndex={-1}>
          <div className="copy">
            <h3 className="release-meta">
              {pending && <img src={mark} alt="" width="20" height="20" />}
              agentsDash {status?.installed}
              {pending && <> → <span className="aqua">{pending.version}</span></>}
              {" · Windows x64"}
            </h3>
            <div className="hint" role="status">
              {checking ? "Checking for updates…" : status ? summary(status) : !error && "Loading update settings…"}
              {notes && <button className="release-notes" disabled={!!busy} onClick={() => void open(notes)}>
                Release notes <Icon name="arrow.up.right" size={11} />
              </button>}
              {error && <div>Couldn’t read or save update information. Try again.</div>}
              {!checking && !error && status?.failed && <div>Couldn’t reach GitHub. Check your connection and try again.</div>}
              {pending && linkError === pending.version && <div>Couldn’t open GitHub in your browser.</div>}
            </div>
          </div>
          <div className="actions">
            {checking ? <button className="command" disabled><span className="spinner" />Checking…</button> : <>
              {pending && <button className="command ignore" disabled={!!busy}
                onClick={() => void run("ignore", pending.version)}>Ignore This Version</button>}
              {release && status.ignored && <button className="command" disabled={!!busy}
                onClick={() => void run("restore")}>Show Update</button>}
              {(!pending || error || status?.failed) && <button className="command" disabled={!!busy}
                onClick={() => { manual.current = true; void run(status ? "check" : "status"); }}>
                {error || status?.failed ? "Try Again" : "Check Now"}
              </button>}
              {pending && download && <button className="command filled" disabled={!!busy} onClick={() => void open(download)}>
                <Icon name="arrow.down" size={13} />Download · {shortBytes(pending.size)}
              </button>}
            </>}
          </div>
        </div>
        <div className="item" id="daily-updates" tabIndex={-1}>
          <div className="copy">
            <h3>Check for updates daily</h3>
            {status && <div className="hint">{status.daily ? "New versions appear in the sidebar. Downloads are manual."
              : "Automatic checks are off. You can still check manually."}</div>}
          </div>
          <input type="checkbox" role="switch" aria-label="Check for updates daily" className="switch"
            checked={status?.daily ?? true} disabled={!status || !!busy}
            onChange={event => void run(event.target.checked ? "enable" : "disable")} />
        </div>
      </div>
    </section>
  );
}
