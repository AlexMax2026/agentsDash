import { memo, useEffect, useState } from "react";
import { dispatch } from "../../shared/bridge";
import { countLabel, number } from "../../shared/format";
import { useHeat } from "../../shared/heat";
import { useApp } from "../../shared/state";
import type { Report, WorkHoursReport } from "../../shared/types";
import { boxOf, FittingText, HeatScale, PlotFooter, radiusOf, WEEKDAYS, WeekGrid } from "./plot";
import { useStatisticsFilters } from "./selection";

const HOURS = 24;
const clock = (hour: number) => String(hour).padStart(2, "0") + ":00";
const LABELS = [0, 6, 12, 18].map((column) => ({ column, text: clock(column) }));
const nameOf = (place: number) => WEEKDAYS[Math.floor(place / HOURS)] + " " + clock(place % HOURS);
const EMPTY: number[] = Array(7 * HOURS).fill(0);

/** The messages of the user by weekday and hour, over all history. */
export function WorkHours({ report }: { report: Report }) {
  const { revision } = useApp();
  const scope = JSON.stringify(useStatisticsFilters());
  const [read, setRead] = useState<{ scope: string; hours: WorkHoursReport } | null>(null);
  const [failed, setFailed] = useState(false);
  // It changes with the index only. After a failure, the next refresh of the page tries again.
  const again = failed ? report : null;
  useEffect(() => {
    let late = false;
    dispatch<WorkHoursReport>(["work-hours", scope]).then(
      (hours) => {
        if (late) return;
        setRead({ scope, hours });
        setFailed(false);
      },
      () => {
        if (!late) setFailed(true);
      },
    );
    return () => {
      late = true;
    };
  }, [again, report.stored, revision, scope]);

  // The hours of another filter never stand in for the ones that are being read.
  const hours = read?.scope === scope ? read.hours : null;
  const [over, setOver] = useState<number | null>(null);
  const hover = hours ? over : null;
  const levels = hours?.levels ?? EMPTY;
  const since = hours?.since && new Date(hours.since).toLocaleDateString("en-US", { month: "short", year: "numeric" });
  return (
    <section className="work">
      <div className="line head">
        <div className="work-title">
          <b>Working time</b>
          <span className="hint">All history</span>
        </div>
        {since && (
          <FittingText
            texts={[`${countLabel(hours.total, "message")} since ${since}`, `${number(hours.total)} since ${since}`]}
            help={
              "Messages you sent, over all history. Tokens would also count the hours in which agents work alone. " +
              "Notices from the agent and messages between sessions are left out."
            }
          />
        )}
      </div>
      <WeekGrid
        name={
          "Messages you sent by weekday and hour" + (hours?.peak != null ? `. Peak ${nameOf(hours.peak)}` : "")
        }
        columns={HOURS}
        labels={LABELS}
        ringed={hover === null ? [] : [{ column: hover % HOURS, row: Math.floor(hover / HOURS) }]}
        onPoint={(cell) => setOver(cell && cell.row * HOURS + cell.column)}
      >
        {(step, rowHeight) => <HourCells step={step} rowHeight={rowHeight} levels={levels} />}
      </WeekGrid>
      <PlotFooter
        facts={
          hours?.day != null &&
          hours.peak != null && (
            <span className="secondary">{`Busiest day ${WEEKDAYS[hours.day]}  ·  Peak ${nameOf(hours.peak)}`}</span>
          )
        }
        reading={
          hours &&
          hover !== null && (
            <>
              <span className="secondary">{nameOf(hover)}</span>
              <b>{countLabel(hours.cells[hover][0], "message")}</b>
              {hours.cells[hover][1] > 0 && (
                <span className="secondary">{`·  on ${countLabel(hours.cells[hover][1], "day")}`}</span>
              )}
            </>
          )
        }
      >
        <div className="plot-key line hint">
          {hours?.total ? (
            <HeatScale
              tone="work"
              level={hover === null ? null : levels[hover]}
              top={`${number(hours.top)}+ messages`}
              help="Shade shows how many messages you sent in that hour, over all weeks."
            />
          ) : hours ? (
            "No messages"
          ) : failed ? (
            "Could not read your messages."
          ) : (
            "Reading your messages…"
          )}
        </div>
      </PlotFooter>
    </section>
  );
}

const HourCells = memo(function HourCells({ step, rowHeight, levels }: { step: number; rowHeight: number; levels: number[] }) {
  const heat = useHeat();
  return levels.map((level, place) => (
    <rect
      key={place}
      {...boxOf(step, rowHeight, { column: place % HOURS, row: Math.floor(place / HOURS) })}
      rx={radiusOf(step)}
      fill={heat("work", level)}
    />
  ));
});
