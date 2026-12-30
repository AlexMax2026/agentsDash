import { Glyph, Segments } from "../../shared/components/Controls";
import { UsageMix } from "../../shared/components/MixRing";
import {
  addDays,
  clockTime,
  countLabel,
  formattedStat,
  fullDay,
  historyDate,
  minutes,
  number,
  outputNote,
  rangeEdges,
  shortDay,
} from "../../shared/format";
import { Icon } from "../../shared/icons";
import { useRead } from "../../shared/read";
import { useApp } from "../../shared/state";
import type { Point, Report, ScopePayload } from "../../shared/types";
import { RankList } from "./RankList";
import { DayStepper, useSelection, useStatisticsFilters } from "./selection";

export const wholeOf = ({ apps, models, points, total }: Report): Point => ({
  start: points[0].start,
  end: points[points.length - 1].end,
  stats: total,
  apps,
  models,
});

export function Breakdown({ point, waiting = false }: {
  point: Point;
  /** The numbers are of another period. They keep the layout and do not show. */
  waiting?: boolean;
}) {
  const { stats } = point;
  return (
    <div className={waiting ? "breakdown waiting" : "breakdown"}>
      <Summary point={point} />
      <div className="hairline vertical" />
      <div inert={waiting}>
        <RankList total={stats} apps={point.apps} models={point.models} />
      </div>
    </div>
  );
}

/** The days or hours up to now. They are a report of their own, whatever dates the calendar shows. */
export function RecentBreakdown({ range, meanwhile }: { range: "7d" | "24h"; meanwhile: Point }) {
  const { readStatistics } = useApp();
  const filters = useStatisticsFilters();
  const { answer, previous } = useRead(
    JSON.stringify([filters, range]),
    () => {
      const scope: ScopePayload =
        range === "24h" ? { history: "recent" } : { history: "range", calendar: true, charts: true };
      return readStatistics<Report>("report", { ...filters, ...scope, edges: rangeEdges(range, new Date()) });
    },
    () => {},
  );
  const report = previous ? null : answer;
  return <Breakdown point={report ? wholeOf(report) : meanwhile} waiting={!report} />;
}

function Summary({ point: { start, end, stats } }: { point: Point }) {
  const { updateView, view: { historyMetric: metric, historyScope: scope } } = useApp();
  const { select, start: first, today } = useSelection();
  const [from, last] = [new Date(start), new Date(end - 1)];
  const content = metric === "Bytes";
  // The toolbar names the full range, so only the ring needs its dates.
  const dates =
    scope === "Day"
      ? fullDay(from)
      : scope === "Last 24h"
        ? `Since ${shortDay(from)}, ${clockTime(start, false)}`
        : scope !== "Full range" || content
          ? `${historyDate(from)} – ${historyDate(last)}`
          : "";
  const note = outputNote(stats);
  const pair = (name: string, value: string) => (
    <div className="pair">
      <span className="secondary">{name}</span>
      <span className="value">{value}</span>
    </div>
  );
  const week = (day: Date) => () => select(day, { historyExplored: false, historyScope: "Week" });
  return (
    <section className="summary digits">
      <div className="line">
        <Segments
          label="Period of the breakdown"
          items={["Full range", "Last 7 days", "Last 24h"]}
          value={scope}
          onChange={(historyScope) => updateView({ historyScope })}
        />
        <span className="spacer" />
        {scope === "Week" && (
          <span className="stepper">
            {from > first && <Glyph name="chevron.left" label="Previous week" onClick={week(addDays(from, -7))} />}
            {last < today && <Glyph name="chevron.right" label="Next week" onClick={week(new Date(end))} />}
          </span>
        )}
      </div>
      {dates && (
        <div className="line">
          <span className="hint cut" title={dates}>{dates}</span>
          {scope === "Day" && (
            <>
              <span className="spacer" />
              <DayStepper />
              <button className="tool aqua" onClick={() => select(from, { historyExplored: true })}>
                Explore day <Icon name="chevron.right" size={12} />
              </button>
            </>
          )}
        </div>
      )}
      {!content && <strong className="value">{formattedStat(stats, metric)}</strong>}
      {metric === "Tokens" ? (
        <>
          {pair("Input incl. cache", number(stats.input))}
          {pair("Cache reads", number(stats.cached))}
          {pair("Cache writes", number(stats.written))}
          {pair("Output", number(stats.output))}
        </>
      ) : (
        <UsageMix stats={stats} height={162}>
          <b>Content</b>
        </UsageMix>
      )}
      {stats.missing > 0 && <span className="hint">{countLabel(stats.missing, "response")} without usage</span>}
      {note && <span className="hint">{note}</span>}
      <div className="hairline" />
      <div className="breakdown-grid">
        {metric !== "Tokens" && pair("Tokens", number(stats.tokens))}
        {pair("Active time", minutes(stats.minutes))}
        {pair("Sessions", number(stats.threads))}
        {pair("Models", number(stats.models))}
      </div>
    </section>
  );
}
