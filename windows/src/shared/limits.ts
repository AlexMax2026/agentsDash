import { useEffect } from "react";
import { hostSend } from "./bridge";
import { useApp } from "./state";

const EVERY = 300_000;
let asked = 0;
let asking: Promise<void> | null = null;

// A client may be renewing its sign-in, so one that was asked finishes after the page is gone.
function ask(): Promise<void> {
  asking ??= hostSend("ask-limits")
    .catch(() => {
      // The report tells why a client did not answer.
    })
    .then(() => {
      asked = Date.now();
      asking = null;
    });
  return asking;
}

/** Check for new installations on return. The helper reuses fresh answers without launching clients. */
export function useLimitsRefresh() {
  const { autoRefresh, refresh, windowFocused } = useApp();
  useEffect(() => {
    if (!autoRefresh) return;
    let timer = 0;
    let followed = true;
    const follow = (interval: number) => {
      timer = window.setTimeout(async () => {
        await ask();
        if (!followed) return;
        refresh();
        follow(EVERY);
      }, Math.max(0, asked + interval - Date.now()));
    };
    follow(windowFocused ? 2_000 : EVERY);
    return () => {
      followed = false;
      clearTimeout(timer);
    };
  }, [autoRefresh, refresh, windowFocused]);
}
