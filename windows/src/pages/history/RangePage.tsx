import { useMemo } from "react";
import { ReportStatus } from "../../shared/components/ReportStatus";
import {
  addDays,
  boundaries,
  compact,
  countLabel,
  formattedStat,
  historyRangeStart,
  midnight,
  quantity,
  shortBytes,
} from "../../shared/format";
import { useRead } from "../../shared/read";
import { useApp } from "../../shared/state";
import type { RangeCharts, Report } from "../../shared/types";
import { ActivityPanel, type Activity } from "./ActivityPanel";
import { Breakdown, RecentBreakdown, wholeOf } from "./Breakdown";
import { measureOf } from "./calendar";
import { Metrics } from "./Metrics";
import { Placeholder } from "./Placeholder";
import { useSelection, useStatisticsFilters } from "./selection";
import { WorkHours } from "./WorkHours";

export function useRange() {
  const { view: { historyRange } } = useApp();
  return () => {
    const today = midnight(new Date());
    return boundaries(historyRangeStart(historyRange, today), addDays(today, 1));
  };
}

export function RangePage() {
  const { readStatistics, reportFooter, view: { historyPeriod, historyRange } } = useApp();
  const filters = useStatisticsFilters();
  const edges = useRange();
  const { answer: report, issue, previous } = useRead(
    JSON.stringify([filters, historyRange]),
    () =>
      readStatistics<Report>("report", {
        ...filters, calendar: true, history: "range", charts: true, offset: 0, edges: edges(),
      }),
    ({ lost, scope, total }) =>
      reportFooter({
        updated: Date.now(),
        summary: `${countLabel(total.threads, "session")}  ·  ${countLabel(total.responses, "response")}`,
        lost: lost ?? null,
        scope,
      }),
  );
  return (
    <>
      <ReportStatus report="history" previous={previous} failed={(previous || !report) && issue !== null} />
      <div className="page-scroll" inert={previous}>
        {report?.charts ? (
          <>
            <Metrics
              total={report.total}
              points={(historyPeriod === "Weekly" && report.weeklyPoints) || report.points}
              running={historyPeriod === "Cumulative" ? report.charts.running : undefined}
            />
            <div className="hairline" />
            <Calendar report={report} charts={report.charts} />
            <p className="hint">
              Local time · Active minutes count once. Content comes from transcripts. Network shows measured gateway
              traffic separately.
            </p>
          </>
        ) : (
          <Placeholder />
        )}
      </div>
    </>
  );
}

function Calendar({ report, charts }: { report: Report; charts: RangeCharts }) {
  const { view: { historyMetric: metric, historyScope: scope } } = useApp();
  const { chosen, select } = useSelection();
  const { points, total, weeklyPoints } = report;
  const activity = useMemo((): Activity => {
    const input = `Input ${compact(total.input, 4)}  ·  `;
    const cached = ` ${compact(total.cached, 4)}  ·  Output ${compact(total.output, 4)}`;
    return {
      title: metric === "Bytes" ? "Logged content in bytes" : metric,
      measure: measureOf(metric),
      metric,
      charts,
      edges: [...points.map(({ start }) => start), points[points.length - 1].end],
      values: points.map(({ stats }) => quantity(stats, metric)),
      read: (day) => [formattedStat(points[day].stats, metric), countLabel(points[day].stats.threads, "session")],
      totals:
        metric === "Tokens"
          ? [input + "Cached reads" + cached, input + "Cached" + cached]
          : metric === "Bytes" && total.bytes !== null
            ? [`↑ ${shortBytes(total.sent)}   ↓ ${shortBytes(total.received)}`]
            : [""],
      totalsHelp:
        metric === "Tokens"
          ? "Input includes cache reads and writes. Cache reads count again each time context is reused."
          : undefined,
    };
  }, [charts, metric, points, total]);

  const day = Number(chosen);
  const picked =
    scope === "Day"
      ? points.find(({ start }) => start === day)
      : scope === "Week"
        ? weeklyPoints?.find(({ start, end }) => start <= day && day < end)
        : undefined;
  const whole = wholeOf(report);
  return (
    <>
      <div className="plots">
        <ActivityPanel
          activity={activity}
          selection={picked ? [picked.start, picked.end] : null}
          onPick={(start, historyScope) => select(new Date(start), { historyExplored: false, historyScope })}
        />
        <div className="hairline vertical" />
        <WorkHours report={report} />
      </div>
      <div className="hairline" />
      {scope === "Last 7 days" || scope === "Last 24h" ? (
        <RecentBreakdown range={scope === "Last 24h" ? "24h" : "7d"} meanwhile={whole} />
      ) : (
        <Breakdown point={picked ?? whole} />
      )}
      <div className="hairline" />
    </>
  );
}
