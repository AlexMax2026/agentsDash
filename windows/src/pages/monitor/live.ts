import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { hostSend } from "../../shared/bridge";
import { countLabel } from "../../shared/format";
import { useApp } from "../../shared/state";
import { rangeTitle } from "../../shared/timeline";
import type { LiveLane, LiveReport } from "../../shared/types";
import { ownClock } from "./ownClock";
import { laneId } from "./words";

export const minutesOf = ({ now, start }: LiveReport) => Math.floor((now - start) / 60_000);
export const periodOf = (report: LiveReport) => "in the " + rangeTitle(minutesOf(report)).toLowerCase();

const waiting = ({ lanes }: LiveReport) =>
  JSON.stringify(
    lanes.flatMap((lane) => (["needs", "yours"].includes(lane.state.group) ? [[laneId(lane), lane.state]] : [])),
  );

/** For a report without bars. A session that is new has none yet. */
export function keepBars(next: LiveReport, last: LiveReport): LiveReport {
  // A session may move between computers. Its cached prompts must never move with it.
  const key = (lane: LiveLane) => (lane.origin?.id ?? "") + "/" + laneId(lane);
  const timelines = new Map(last.lanes.map(lane => [key(lane), lane.timeline]));
  const lanes = next.lanes.map(lane => ({ ...lane, timeline: lane.timeline ?? timelines.get(key(lane)) }));
  return { ...next, time: last.time, usage: last.usage, lanes };
}

interface Live {
  report: LiveReport | null;
  issue: string | null;
}

/** Polls the live report while visible (even behind other windows); most polls omit bars to reduce work. */
export function useLive(opened: string | null, width: number): Live {
  const { followPricing, hostState, keepComputers, paused, reportFooter, revision,
    view: { interval, monitorMinutes: minutes }, windowVisible } = useApp();
  const words = hostState?.connection?.liveWords;
  const [live, setLive] = useState<Live>({ report: null, issue: null });
  const axis = useRef(width);
  const last = useRef<LiveReport | null>(null);
  const bars = useRef({ scope: "", time: 0 });
  const answered = useRef("");
  useLayoutEffect(() => {
    axis.current = width;
  });
  const running = windowVisible && !paused;
  // Every row is there while the view stands still.
  const need = JSON.stringify([revision, minutes, paused, words, paused ? null : opened]);
  const measured = width > 0;
  useEffect(() => {
    if (!measured || (!running && last.current && answered.current === need)) return;
    let active = true;
    let timer = 0;
    const read = async () => {
      const kept = last.current;
      const scope = { minutes, width: axis.current, open: paused ? null : opened ? [opened] : [], prices: true };
      const name = JSON.stringify([words, scope]);
      const ask = (bars: boolean) => hostSend<LiveReport>("now", { ...scope, bars }).then(ownClock);
      // Bars are used again for at most one column on a short axis, and never longer than 15 seconds.
      let whole =
        !kept?.time ||
        bars.current.scope !== name ||
        Date.now() - bars.current.time >= Math.min(15, minutes) * 1000 ||
        kept.lanes.some(({ timeline, origin }) => !timeline && origin?.here !== false);
      try {
        let report = await ask(whole);
        // The time axis shows what waits for the user too, so both change together.
        if (active && !whole && waiting(report) !== waiting(kept!)) {
          whole = true;
          report = await ask(true);
        }
        if (!active) return;
        if (whole) bars.current = { scope: name, time: Date.now() };
        else report = keepBars(report, kept!);
        keepComputers(report.computers);
        last.current = report;
        answered.current = need;
        setLive({ report, issue: null });
        followPricing(report.pricing);
        reportFooter({
          updated: report.now,
          summary: countLabel(report.lanes.length, "session") + " " + periodOf(report),
          lost: report.lost ?? null,
          scope: report.scope,
        });
      } catch (error) {
        if (!active) return;
        const issue = error instanceof Error ? error.message : String(error);
        setLive({ report: last.current, issue });
        reportFooter({ issue });
      }
      if (running) timer = window.setTimeout(read, interval * 1000);
    };
    void read();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [followPricing, interval, keepComputers, words, measured, minutes, need, opened, paused, reportFooter, running]);
  return live;
}
