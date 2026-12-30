import { useEffect, useState } from "react";
import { dispatch } from "../../shared/bridge";
import { NoCalls } from "../../shared/components/InspectorContent";
import { hasLocalSession, sessionId } from "../../shared/sessions";
import { useSize } from "../../shared/size";
import { useApp } from "../../shared/state";
import { useTrace } from "../../shared/trace";
import type { Report, ScopePayload, SessionRow, Stats } from "../../shared/types";
import type { Family, Part } from "./family";
import { SessionCalls } from "./SessionCalls";
import { SessionHeader } from "./SessionHeader";
import { SplitBand, SubagentTable } from "./SessionSubagents";
import { SessionSummary } from "./SessionSummary";

export function SessionDetail({ row, parent, family, list, scope, allSubagents, onAllSubagents }: {
  row: SessionRow;
  parent?: SessionRow;
  family?: Family;
  list: Report;
  scope: ScopePayload;
  allSubagents: boolean;
  onAllSubagents: (all: boolean) => void;
}) {
  const { back, collectorActive, drillDown, paused, updateView } = useApp();
  const { content, direction, edges, window } = scope;
  const { app, thread } = row;
  // Without a start, the range is all there is.
  const range = edges![0] ? { start: edges![0], end: edges![1] } : {};
  const live = hasLocalSession(row) && collectorActive && !paused && !drillDown?.span && back !== "history";
  const trace = useTrace({ app, thread, computer: scope.computer, content, direction, window, ...range }, live, { row, read: list });
  // A root with subagents reads its whole family. A subagent reads only itself.
  const whole = family?.root === row && family.subagents.length ? family : undefined;
  const split = family?.subagents.length ? family : undefined;
  const { report, issue } = useSessionReport(row, scope, whole?.stats);
  const [part, setPart] = useState<Part>("all");
  const [box, { width }] = useSize<HTMLDivElement>();
  const open = (next: SessionRow) => updateView({ sessionId: sessionId(next) });
  const showRest = () => {
    onAllSubagents(true);
    open(split!.root);
    // A selected subagent gives way to its root, whose detail draws the table with the next frame.
    requestAnimationFrame(() =>
      document.querySelector(".sessions-page .subagents-table")?.scrollIntoView({ block: "start", behavior: "smooth" }));
  };
  return (
    <section className="detail" aria-label="Selected session">
      <SessionHeader row={row} parent={parent} family={family} report={report} control={trace.control} />
      <div className="hairline" />
      {trace.issue && <div className="issue danger" role="alert">{trace.issue}</div>}
      <div className="content" ref={box}>
        {split && (
          <>
            <SplitBand family={split} selected={row} onOpen={open} onRest={showRest} />
            <div className="hairline" />
          </>
        )}
        <SessionSummary row={row} family={whole} part={whole ? part : "all"} onPart={setPart}
          report={report} issue={issue} width={width} />
        {whole && <SubagentTable family={whole} all={allSubagents} onAll={onAllSubagents} onOpen={open} />}
        <div className="hairline" />
        {trace.data?.stats ? <SessionCalls data={trace.data} trace={trace} /> : <NoCalls trace={trace} />}
      </div>
    </section>
  );
}

/** Keeps the previous report visible while a newer answer is in flight. */
function useSessionReport(row: SessionRow, scope: ScopePayload, family?: Stats) {
  const { followPricing, revision } = useApp();
  const [report, setReport] = useState<Report | null>(null);
  const [issue, setIssue] = useState<string | null>(null);
  const question = JSON.stringify(sessionScope(row, scope, family));
  // Late records can change the totals without moving the last call.
  const { events } = family ?? row.stats;
  useEffect(() => {
    let active = true;
    dispatch<Report>(["report", question])
      .then((found) => {
        if (!active) return;
        setReport(found);
        setIssue(null);
        followPricing(found.pricing);
      })
      .catch((error) => {
        if (active) setIssue(error instanceof Error ? error.message : String(error));
      });
    return () => {
      active = false;
    };
  }, [events, followPricing, question, revision]);
  return { report, issue };
}

/** Asks for one session, or for it with all its subagents when their total is given. The chart covers the time that
 * they were active, with a small margin. */
export function sessionScope({ app, stats: own, thread }: SessionRow, scope: ScopePayload, family?: Stats): ScopePayload {
  const { context: _context, sessionOrder: _order, ...kept } = scope;
  const stats = family ?? own;
  const [from, until] = scope.edges!;
  const [first, last] = [stats.first ?? from, stats.last ?? until];
  const edges = moments(first, last, from, until);
  return { ...kept, sessionDetail: true, family: !!family, prices: true, app, thread, state: "", offset: 0, edges };
}

function moments(first: number, last: number, from: number, until: number): number[] {
  const margin = Math.floor((last - first) / 50);
  const end = Math.min(Math.max(last + 1 + margin, first + 10_000), until);
  const start = Math.max(from, Math.min(first - margin, end - 10_000));
  const count = Math.min(180, Math.max(1, Math.floor((end - start) / 1000)));
  return Array.from({ length: count + 1 }, (_, i) => start + Math.floor(((end - start) * i) / count));
}
