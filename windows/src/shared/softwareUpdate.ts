import { useCallback, useEffect, useRef, useState } from "react";
import { dispatch, isTauri } from "./bridge";

export interface UpdateStatus {
  installed: string;
  daily: boolean;
  checkedAt: number | null;
  nextCheckIn: number | null;
  failed: boolean;
  ignored: boolean;
  release: {
    version: string;
    notes: string;
    notesUrl: string;
    downloadUrl: string;
    size: number;
  } | null;
}

type Action = "status" | "auto" | "check" | "enable" | "disable" | "ignore" | "restore";

export function useSoftwareUpdate() {
  const [status, setStatus] = useState<UpdateStatus>();
  const [busy, setBusy] = useState<Action>();
  const [error, setError] = useState(false);
  const [due, setDue] = useState<number>();
  const running = useRef(false);
  const desktop = isTauri();

  const run = useCallback(async (action: Action, version?: string) => {
    if (running.current) return;
    running.current = true;
    setBusy(action);
    setError(false);
    try {
      const args = ["software-update", "windows", action];
      if (version) args.push(version);
      const reply = await dispatch<UpdateStatus>(args);
      setStatus(reply);
      // Rust decides whether enabling checks requires a network request.
      const delay = action === "enable" ? 0 : reply.nextCheckIn;
      setDue(reply.daily && delay != null ? Date.now() + delay * 1000 : undefined);
    } catch {
      setError(true);
      // If the local bridge itself failed, reread the saved schedule without polling.
      setDue(Date.now() + 60 * 60 * 1000);
    } finally {
      running.current = false;
      setBusy(undefined);
    }
  }, []);

  useEffect(() => {
    if (desktop) void run("status");
  }, [desktop, run]);

  useEffect(() => {
    if (due == null || busy) return;
    let timer: number;
    const schedule = () => {
      clearTimeout(timer);
      const remaining = due - Date.now();
      // A clock rollback can exceed the browser timer range. Ask Rust to recalculate the daily deadline.
      if (remaining > 86_400_000) void run("auto");
      else if (remaining <= 0) void run(error ? "status" : "auto");
      else timer = window.setTimeout(schedule, remaining);
    };
    schedule();
    window.addEventListener("focus", schedule);
    document.addEventListener("visibilitychange", schedule);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", schedule);
      document.removeEventListener("visibilitychange", schedule);
    };
  }, [due, busy, error, run]);

  return desktop ? { status, busy, error, run, available: !!status?.release && !status.ignored } : undefined;
}

export type SoftwareUpdateState = NonNullable<ReturnType<typeof useSoftwareUpdate>>;
