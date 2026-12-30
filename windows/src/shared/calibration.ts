import { useEffect, useState } from "react";
import type { Calibration } from "./types";

/** How long the result of a check of all history files stays on screen, in milliseconds. */
const RESULT = 7000;

export const isCalibrating = ({ phase }: Calibration) =>
  phase === "queued" || phase === "discovering" || phase === "indexing";

/** The check that runs, and for a few seconds after its end how it went. */
export function useCalibration(status: Calibration | undefined): Calibration | null {
  const running = status !== undefined && isCalibrating(status);
  const ended = status && !running && status.phase !== "idle" ? status.stamp : 0;
  const [fresh, setFresh] = useState(0);
  useEffect(() => {
    const left = ended + RESULT - Date.now();
    if (left <= 0) return;
    setFresh(ended);
    const timer = setTimeout(() => setFresh(0), left);
    return () => clearTimeout(timer);
  }, [ended]);
  return status && (running || (ended !== 0 && ended === fresh)) ? status : null;
}
