import type { CSSProperties } from "react";
import { compact, countLabel, formattedStat, number, outputNote, quantity, shortBytes } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { useApp } from "../../shared/state";
import type { Point, RangeCharts, Stats } from "../../shared/types";
import { METRICS, sparkValues, type Metric } from "./calendar";

export function Metrics({ total, points, running, day = false }: {
  total: Stats;
  points: Point[];
  /** What the range had reached by each day, in place of the amounts of its days or weeks. */
  running?: RangeCharts["running"];
  day?: boolean;
}) {
  const { updateView, view: { historyMetric } } = useApp();
  // The hours of a day have no count of distinct models.
  const selected = day && historyMetric === "Models used" ? "Bytes" : historyMetric;
  const metrics = (Object.keys(METRICS) as Metric[]).slice(0, day ? 4 : 5);
  return (
    <div className={day ? "metrics day" : "metrics"}>
      {metrics.map((metric) => {
        const { chart, icon, tint, title } = METRICS[metric];
        const [figure, unit] = formattedStat(total, metric).split(/ (.*)/);
        return (
          <button
            key={metric}
            aria-pressed={metric === selected}
            title={helpOf(metric, total)}
            style={{ "--accent": `var(--${tint})` } as CSSProperties}
            onClick={() => updateView({ historyMetric: metric, ...(metric !== historyMetric && { historyOrder: null }) })}
          >
            <span className="name">
              <Icon name={icon} size={15} />
              {title}
            </span>
            <span className="figure digits">
              <span>
                {figure}
                {unit && <small>{unit}</small>}
              </span>
              <Spark
                values={sparkValues(
                  running?.[chart]?.map((reached) => reached ?? 0) ?? points.map(({ stats }) => quantity(stats, metric)),
                )}
              />
            </span>
            {day && <span className="hint cut">{noteOf(metric, total)}</span>}
          </button>
        );
      })}
    </div>
  );
}

function helpOf(metric: Metric, total: Stats): string {
  switch (metric) {
    case "Bytes":
      return "Visible transcript bytes, including encoded attachments. Excludes network overhead and unobserved payloads.";
    case "Tokens":
      return [
        `Reported usage. Cache reads ${number(total.cached)} · writes ${number(total.written)}.`,
        `${countLabel(total.missing, "response")} without usage.`,
        outputNote(total),
      ].join(" ");
    case "Active time":
      return "Each minute containing an event counts once, even if sessions overlap.";
    default:
      return metric;
  }
}

function noteOf(metric: Metric, { input, models, output, received, responses, sent }: Stats): string {
  switch (metric) {
    case "Bytes":
      return `↑ ${shortBytes(sent)}   ↓ ${shortBytes(received)}`;
    case "Tokens":
      return `${compact(input, 4)} in  ·  ${compact(output, 4)} out`;
    case "Active time":
      return "Unique active minutes";
    default:
      return `${countLabel(responses, "response")} · ${countLabel(models, "model")}`;
  }
}

function Spark({ values }: { values: number[] }) {
  const peak = Math.max(...values);
  if (!(peak > 0)) return <span className="spark none" />;
  return (
    <span className="spark" style={{ "--slot": `${100 / values.length}%` } as CSSProperties}>
      {values.map((value, i) => <i key={i} style={{ height: `${(100 * value) / peak}%` }} />)}
    </span>
  );
}
