import { useContext } from "react";
import { tipOf, useTip } from "../../shared/components/TipLayer";
import { behindLabel, behindTime, clockTime } from "../../shared/format";
import { toneColor } from "../../shared/logos";
import { agentName } from "../../shared/rules";
import { useFitting } from "../../shared/size";
import { OVERVIEW_LABELS, useApp } from "../../shared/state";
import type { Behind, OverviewPace } from "../../shared/types";
import { MINUTE, POINTS } from "./hour";
import { HourCursor, LiveLines } from "./HourPlot";
import { PageLink } from "./PageLink";
import { METRICS, useSelection } from "./selection";

/** When the two minutes behind a point ended. */
export const paceTime = (pace: OverviewPace, point: number) => pace.start + (point + 2) * MINUTE;

export function OverviewLive({ pace, seen, behind }: { pace: OverviewPace; seen: number; behind?: Behind[] }) {
  const { navigate } = useApp();
  const [{ metric, grouping }] = useSelection();
  const unit = metric === "Tokens" ? " tok/min" : metric === "Request I/O" ? " msg/min" : "/min";
  const format = (value: number) => metric === "Request I/O" && !Number.isInteger(value)
    ? value.toFixed(1) : METRICS[metric].text(value);
  const perMinute = (value: number) => format(value) + unit;
  const late = behindLabel(behind);
  const [room, named] = useFitting<HTMLSpanElement>(1, late);
  const { point } = useContext(HourCursor);
  const tip = useTip();
  const at = point ?? POINTS - 1;
  const amount = (values: number[], unit = "") => (at < pace.known ? format(values[at]) + unit : null);
  const name = (line: OverviewPace["lines"][number]) => agentName(line.name) || "Unknown";
  const shown = pace.lines.length > 4 ? 3 : pace.lines.length;
  const rest = pace.lines.slice(shown);
  const openMonitor = () => navigate("monitor");
  const time = (i: number) => paceTime(pace, i);
  return (
    <section className="cell live">
      <div className="head">
        <PageLink title="Live" page="Monitor" open={openMonitor} />
        <span className="behind hint gold" ref={room} title={late}>{named ? late : behindTime(behind)}</span>
        <span
          className="figure"
          title={
            pace.known === POINTS
              ? "Average of the last 2 minutes"
              : seen
                ? `Data available through ${clockTime(seen, false)}`
                : "No usage recorded yet"
          }
        >
          {amount(pace.totals) ?? "—"}
          <small>{unit}</small>
        </span>
      </div>
      <div className="live-key" role="group" aria-label={OVERVIEW_LABELS[metric] + " per minute by " + (grouping === "App" ? "agent" : "model")}>
        {pace.lines.slice(0, shown).map((line) => (
          <span key={line.model} title={line.model || "Unknown"}>
            <i style={{ background: toneColor(line.tone) }} />
            <span className="cut">{name(line)}</span>
            <b>{amount(line.values) ?? "—"}</b>
          </span>
        ))}
        {rest.length > 0 && (
          <span
            className="secondary"
            {...tip(() =>
              tipOf("More groups", rest.map((line) => [name(line), amount(line.values, unit) ?? "Unknown"])),
            )}
          >
            +{rest.length} more
          </span>
        )}
      </div>
      <LiveLines
        pace={pace} format={format} label={OVERVIEW_LABELS[metric]}
        time={time}
        open={openMonitor}
        content={(i) =>
          tipOf(
            clockTime(time(i), false),
            i < pace.known
              ? [
                  ["Total", perMinute(pace.totals[i])],
                  ...[...pace.lines]
                    .sort((a, b) => b.values[i] - a.values[i])
                    .map((line): [string, string] => [name(line), perMinute(line.values[i])]),
                ]
              : [["Usage", "Unknown"]],
          )
        }
      />
    </section>
  );
}
