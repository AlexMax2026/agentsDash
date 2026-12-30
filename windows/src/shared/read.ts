import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { NOTHING_READ, useApp } from "./state";

interface Read<T> {
  /** Stays until the next one is there. */
  answer: T | null;
  /** The answer is to the question before this one. */
  previous: boolean;
  issue: string | null;
}

/**
 * What a page shows of the local index. It is read when the page opens, when the question or the data changes, and
 * every few seconds, `pause` at least, while the page can refresh and has no session open over it. An answer
 * that a newer read overtook is dropped.
 */
export function useRead<T>(
  question: string,
  ask: () => Promise<T>,
  arrived: (answer: T) => void,
  pause = 5,
): Read<T> {
  const { autoRefresh, reportFooter, revision, trace, view: { interval } } = useApp();
  const watched = autoRefresh && !trace;
  const [shown, setShown] = useState<{ question: string; answer: T } | null>(null);
  const [issue, setIssue] = useState<string | null>(null);
  const latest = useRef({ ask, arrived });
  useLayoutEffect(() => {
    latest.current = { ask, arrived };
  });
  const state = useRef({ turn: 0, reading: false });

  const read = useCallback(async () => {
    const turn = ++state.current.turn;
    state.current.reading = true;
    const overtaken = () => turn !== state.current.turn;
    try {
      const answer = await latest.current.ask();
      if (overtaken()) return;
      setShown({ question, answer });
      setIssue(null);
      latest.current.arrived(answer);
    } catch (error) {
      if (overtaken()) return;
      const message = error instanceof Error ? error.message : String(error);
      setIssue(message);
      reportFooter({ issue: message });
    }
    state.current.reading = false;
  }, [question, reportFooter]);

  useEffect(() => {
    setIssue(null);
    void read();
    return () => {
      state.current = { turn: state.current.turn + 1, reading: false };
    };
  }, [read, revision]);
  useEffect(() => {
    if (!watched) return;
    const timer = setInterval(() => {
      if (!state.current.reading) void read();
    }, Math.max(interval, pause) * 1000);
    return () => clearInterval(timer);
  }, [interval, pause, read, watched]);

  return { answer: shown?.answer ?? null, previous: shown !== null && shown.question !== question, issue };
}

/** For a page that shows nothing rather than the numbers of another computer than the chosen one. */
export function useEmptyFooter(empty: boolean) {
  const { reportFooter } = useApp();
  useEffect(() => {
    if (empty) reportFooter(NOTHING_READ);
  }, [empty, reportFooter]);
}
