import { useMemo } from "react";
import { hub } from "../../shared/bridge";
import { TrafficList } from "../../shared/components/TrafficList";
import { HERE } from "../../shared/computers";
import { countLabel, fullDay, shortBytes } from "../../shared/format";
import { useRead } from "../../shared/read";
import { useApp } from "../../shared/state";
import type { WireSeries } from "../../shared/types";
import { ActivityPanel, type Activity } from "./ActivityPanel";
import { DayStepper, useFilters, useSelection } from "./selection";
import { useRange } from "./RangePage";

export function Gateway() {
  const { hostState, keepComputers, reportFooter, selectFilter, filters: { computer }, updateView, view: { historyPeriod, historyRange } } = useApp();
  const { chosen, select } = useSelection();
  const filters = { ...useFilters(), computer };
  const range = useRange();
  const { answer, issue, previous } = useRead(
    JSON.stringify([filters, historyRange]),
    async () => {
      const edges = range();
      const scope = { ...filters, edges, start: edges[0], end: edges[edges.length - 1], cumulative: false };
      return { edges, wire: await hub<WireSeries>("flows", scope) };
    },
    ({ wire }) => {
      keepComputers(wire.computers);
      if (computer && computer !== HERE && !wire.computers?.some(c => c.id === computer)) selectFilter("computer", "");
      reportFooter({ updated: Date.now(), summary: "Recorded gateway traffic", lost: null, scope: wire.scope });
    },
  );
  const activity = useMemo((): Activity | null => {
    if (!answer) return null;
    const { edges, wire: { charts, count, counts, received, sent, values } } = answer;
    return {
      title: "Gateway traffic",
      measure: "gateway bytes",
      metric: "Bytes",
      charts,
      edges,
      values,
      read: (day) =>
        counts[day]
          ? [shortBytes(values[day]), countLabel(counts[day], "request")]
          : ["No recorded traffic", "Coverage unknown"],
      totals: [
        count
          ? `↑ ${shortBytes(sent)}    ↓ ${shortBytes(received)}   ·   ${countLabel(count, "request")}`
          : "No recorded traffic · Coverage unknown",
      ],
    };
  }, [answer]);
  if (issue) return <p className="hint">Could not load measured traffic.</p>;
  if (!answer || !activity || previous) {
    return (
      <p>
        <span className="spinner" />
      </p>
    );
  }
  const day = Number(chosen);
  const days = hostState?.gateway?.config.days;
  const several = (answer.wire.computers?.length ?? 0) > 1;
  const remote = computer && computer !== HERE && !answer.wire.computers?.some(c => c.here && c.id === computer);
  const index = answer.edges.indexOf(day);
  return (
    <div className="page-scroll">
      <ActivityPanel
        activity={activity}
        selection={[day, day + 1]}
        onPick={(start) => {
          select(new Date(start), { historyExplored: false });
          // One day of requests is listed, so a week opens on its first day.
          if (historyPeriod !== "Daily") updateView({ historyPeriod: "Daily" });
        }}
      />
      {days !== undefined && (
        <p className="hint kept">
          Request details are kept for {countLabel(days, "day")} ·{" "}
          {filters.project || filters.search
            ? "Project filters and search include only that retained period."
            : "Daily totals stay · Empty days have no recorded traffic."}
        </p>
      )}
      <div className="hairline" />
      {several && <p className="hint kept">Requests are listed only on the computer that sent them.</p>}
      {remote ? (
        <div className="traffic">
          <div className="bar">
            <b>{fullDay(chosen)}</b>
            <span>{countLabel(answer.wire.counts[index] ?? 0, "request")} · {shortBytes(answer.wire.values[index])}</span>
            <span className="spacer" /><DayStepper />
          </div>
        </div>
      ) : (
        <TrafficList key={day} day={chosen} recorded={answer.wire.counts[index]}>
          <DayStepper />
        </TrafficList>
      )}
    </div>
  );
}
