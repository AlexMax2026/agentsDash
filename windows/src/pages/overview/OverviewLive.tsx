import { useContext } from "react";
import { tipOf, useTip } from "../../shared/components/TipLayer";
import { behindLabel, behindTime, clockTime } from "../../shared/format";
import { toneColor } from "../../shared/logos";
import { useFitting } from "../../shared/size";
import { useApp } from "../../shared/state";
import type { Behind, OverviewPace } from "../../shared/types";
import { MINUTE, POINTS } from "./hour";
import { HourCursor, LiveLines, tokenRate } from "./HourPlot";
import { PageLink } from "./PageLink";

const perMinute = (value: number) => tokenRate(value) + " tok/min";
/** When the two minutes behind a point ended. */
export const paceTime = (pace: OverviewPace, point: number) => pace.start + (point + 2) * MINUTE;

/** Tokens per minute over the last hour. Monitor has the details. */
export function OverviewLive({ pace, seen, behind }: { pace: OverviewPace; seen: number; behind?: Behind[] }) {
  const { navigate } = useApp();
  const late = behindLabel(behind);
  const [room, named] = useFitting<HTMLSpanElement>(1, late);
  const { point } = useContext(HourCursor);
  const tip = useTip();
  const at = point ?? POINTS - 1;
  const amount = (values: number[], unit = "") => (at < pace.known ? tokenRate(values[at]) + unit : null);
  const name = (line: OverviewPace["lines"][number]) => line.name || "Unknown";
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
              ? "All models, average of the last 2 minutes"
              : seen
                ? `Unknown since ${clockTime(seen, false)}, when the collector last answered`
                : "No usage recorded yet"
          }
        >
          {amount(pace.totals) ?? "—"}
          <small> tok/min</small>
        </span>
      </div>
      <div className="live-key" role="group" aria-label="Tokens per minute by model">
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
              tipOf("More models", rest.map((line) => [name(line), amount(line.values, " tok/min") ?? "Unknown"])),
            )}
          >
            +{rest.length} more
          </span>
        )}
      </div>
      <LiveLines
        pace={pace}
        time={time}
        open={openMonitor}
        content={(i) =>
          tipOf(
            clockTime(time(i), false),
            i < pace.known
              ? [
                  ["All models", perMinute(pace.totals[i])],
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
