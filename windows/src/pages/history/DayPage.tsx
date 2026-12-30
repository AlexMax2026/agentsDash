import { PageActions } from "../../shared/components/PageActions";
import { useState } from "react";
import { Segments } from "../../shared/components/Controls";
import { FirstRead } from "../../shared/components/Blank";
import { ReportStatus } from "../../shared/components/ReportStatus";
import { SeriesMark } from "../../shared/components/SeriesMark";
import { Trend } from "../../shared/components/Trend";
import { addDays, boundaries, countLabel, formattedStat, fullDay, historyDate, quantity } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { agentMarkUrl, familyLogoUrl, toneColor } from "../../shared/logos";
import { useRead } from "../../shared/read";
import { agentName, agentTone, modelInfo, shortModelName } from "../../shared/rules";
import { useApp } from "../../shared/state";
import type { Point, Report, ScopePayload } from "../../shared/types";
import { hourlyMetric, METRICS, rowColor, type KeyItem } from "./calendar";
import { Metrics } from "./Metrics";
import { FittingKey } from "./plot";
import { Placeholder } from "./Placeholder";
import { RankList } from "./RankList";
import { DayStepper, useSelection, useStatisticsFilters } from "./selection";
import { SessionTable } from "./SessionTable";

export function DayBar() {
  const { updateView } = useApp();
  const { chosen } = useSelection();
  return (
    <PageActions>
      <button className="tool aqua" aria-label="Back to History" onClick={() => updateView({ historyExplored: false })}>
        <Icon name="chevron.left" size={13} weight={1.8} />
        Activity
      </button>
      <b title={fullDay(chosen)}>{historyDate(chosen)}</b>
      <DayStepper />
    </PageActions>
  );
}

export function DayPage() {
  const { openSessionsForSpan, readStatistics, reportFooter, setTrace, view: { sessionOrder } } = useApp();
  const { chosen } = useSelection();
  const filters = useStatisticsFilters();
  const end = addDays(chosen, 1);
  const day = { start: Number(chosen), end: Number(end) };
  const read = (scope: ScopePayload) =>
    readStatistics<Report>("report", { ...filters, ...scope, edges: boundaries(chosen, end, true) });

  const question = JSON.stringify([filters, day.start]);
  const hours = useRead(
    question,
    () => read({ history: "hours", offset: 0 }),
    ({ lost, scope, total }) =>
      reportFooter({
        updated: Date.now(),
        summary: `${countLabel(total.threads, "session")}  ·  ${countLabel(total.responses, "response")}`,
        lost: lost ?? null,
        scope,
      }),
  );
  const [page, setPage] = useState({ question, offset: 0 });
  const offset = page.question === question ? page.offset : 0;
  const turn = (to: number) => setPage({ question, offset: to });
  const sessions = useRead(
    JSON.stringify([question, offset, sessionOrder]),
    async () => ({ offset, report: await read({ history: "sessions", offset, sessionOrder }) }),
    ({ report: { threadCount } }) => {
      if (offset && offset >= threadCount) turn(0);
    },
  );

  const report = hours.answer;
  const previous = hours.previous || sessions.previous;
  const current = report !== null && sessions.answer !== null && !previous;
  return (
    <>
      <ReportStatus
        report="history"
        previous={previous}
        failed={!current && (hours.issue !== null || sessions.issue !== null)}
      />
      <div className="page-scroll" inert={previous}>
        {report ? (
          <>
            <Metrics total={report.total} points={report.points} day />
            <div className="hairline" />
            <div className="hours">
              <Hours
                report={report}
                onDrill={(point) => openSessionsForSpan("history", point, [day.start, day.end])}
              />
              <div className="hairline vertical" />
              <RankList total={report.total} apps={report.apps} models={report.models} narrow />
            </div>
            <div className="hairline" />
          </>
        ) : (
          <Placeholder day />
        )}
        {sessions.answer ? (
          <SessionTable
            rows={sessions.answer.report.threads}
            count={sessions.answer.report.threadCount}
            offset={sessions.answer.offset}
            onTurn={turn}
            onOpen={({ app, thread }) => setTrace({ app, thread, ...day, computer: filters.computer })}
            onBrowse={() => report && openSessionsForSpan("history", { ...day, stats: report.total, apps: [], models: [] })}
          />
        ) : (
          !sessions.issue && <FirstRead>Reading the sessions…</FirstRead>
        )}
      </div>
    </>
  );
}

function Hours({ report, onDrill }: { report: Report; onDrill: (hour: Point) => void }) {
  const { updateView, view } = useApp();
  const { historyGroup, historySegment } = view;
  const byApp = historyGroup === "App";
  const metric = hourlyMetric(view);
  const content = ["Bytes", "Sent", "Received"].includes(metric);
  const groups = [...(byApp ? report.apps : report.models)].sort((a, b) => (a.name < b.name ? -1 : 1));
  const items = groups.map(({ name, stats }): KeyItem => {
    const { family, tone } = modelInfo(name);
    return {
      name: byApp ? agentName(name) : shortModelName(name),
      tone: byApp ? agentTone(name) : tone,
      family,
      logo: byApp ? agentMarkUrl(name) : familyLogoUrl(family),
      amount: quantity(stats, metric),
      value: formattedStat(stats, metric),
      help: `${agentName(name)} ${formattedStat(stats, metric)}`,
    };
  });
  return (
    <section className="hour-chart">
      <div className="line">
        <span className="title">{content ? METRICS.Bytes.title : metric} per hour</span>
        {content && (
          <Segments
            label="Direction"
            items={["Total", "Sent", "Received"]}
            value={historySegment}
            onChange={(historySegment) => updateView({ historySegment })}
          />
        )}
        <span className="spacer" />
        <span className="hint">Group by</span>
        <Segments
          label="Group by"
          items={[["App", "Agent"], "Model"]}
          value={historyGroup}
          onChange={(historyGroup) => updateView({ historyGroup })}
        />
      </div>
      <div className="line legend">
        <FittingKey
          items={[...items].sort((a, b) => b.amount - a.amount)}
          most={4}
          entry={({ help, logo, name, tone }) => (
            <span key={name} className="line" title={help}>
              <SeriesMark logo={logo} color={toneColor(tone)} />
              <span className="secondary">{name}</span>
            </span>
          )}
        />
        {["Sessions", "Active time"].includes(metric) && <span className="hint">Per group · may overlap</span>}
      </div>
      <Trend
        key={metric}
        points={report.points}
        total={report.total}
        metric={metric}
        series={groups.map(({ name }, i) => ({
          name: items[i].name,
          color: rowColor(name, byApp),
          values: report.points.map((point) => {
            const group = (byApp ? point.apps : point.models).find((row) => row.name === name);
            return group ? quantity(group.stats, metric) : 0;
          }),
        }))}
        onDrill={onDrill}
      />
    </section>
  );
}
