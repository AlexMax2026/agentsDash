import { useApp } from "../state";
import { Icon } from "../icons";

const STATES = {
  starting: "Starting collector…",
  stopping: "Stopping collector…",
  running: "Collector running",
  delayed: "Collector heartbeat delayed",
  paused: "Collector stopped",
  failed: "Collector stopped by an error",
};

export function CollectorBadge() {
  const { calibrating, hostFatal, hostState } = useApp();
  const { state, issue } = hostState?.collection ?? { state: "starting", issue: null };
  const warning = hostFatal !== null || state === "delayed" || state === "failed";
  return (
    <span
      className={warning ? "collector gold" : "collector"}
      title={
        issue ??
        "The collector runs in the background. It keeps indexing while this window is closed and stops when you quit."
      }
    >
      {warning ? (
        <Icon name="exclamationmark.triangle.fill" size={14} />
      ) : state === "starting" || state === "stopping" ? (
        <span className="spinner" />
      ) : (
        <i style={{ background: `var(--${state === "running" ? "aqua" : "secondary-ink"})` }} />
      )}
      {hostFatal !== null ? "Monitoring stopped" : state === "running" && calibrating ? "Collector indexing" : STATES[state]}
    </span>
  );
}

export function CollectorControl() {
  const { hostAction, hostState } = useApp();
  const state = hostState?.collection.state ?? "starting";
  if (state === "running" || state === "delayed" || state === "stopping") {
    return (
      <button
        className="command"
        disabled={state === "stopping"}
        title="Stop indexing and disconnect the gateway."
        onClick={() => void hostAction("pause")}
      >
        <Icon name="stop.fill" size={13} />
        Stop collector
      </button>
    );
  }
  return (
    <button
      className="command filled"
      disabled={state === "starting"}
      title="Index Codex, Claude Code and Antigravity logs locally and follow changes in the background."
      onClick={() => void hostAction("resume")}
    >
      <Icon name="play.fill" size={15} />
      Start collector
    </button>
  );
}
