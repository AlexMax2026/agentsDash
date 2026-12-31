import type { CSSProperties, ReactNode } from "react";
import { agentName } from "../../shared/rules";
import { Segments } from "../../shared/components/Controls";
import { tipOf, useTip } from "../../shared/components/TipLayer";
import {
  compact,
  historyRangeTitle,
  number,
  percent,
  RECENT_RANGES,
  shortBytes,
  tierPercentage,
} from "../../shared/format";
import { Icon } from "../../shared/icons";
import { toneColor } from "../../shared/logos";
import { OVERVIEW_LABELS, useApp, type OverviewSelection } from "../../shared/state";
import type { OverviewReport, OverviewBand, OverviewDistribution } from "../../shared/types";
import { PageLink } from "./PageLink";
import { METRICS, useSelection } from "./selection";

type Range = OverviewReport["usage"]["ranges"][number];
const SCALE =
  "Widths use a square root scale. A shared message can count toward multiple models but only once in the total.";

export function OverviewModels({ ranges, distributions }: { ranges: Range[]; distributions: OverviewDistribution[] }) {
  const { openModels } = useApp();
  const tip = useTip();
  const [{ range: chosen, metric, grouping }, select] = useSelection();
  const index = RECENT_RANGES.indexOf(chosen);
  const range = ranges[index], distribution = distributions[index];
  const title = grouping === "App" ? "Agents" : "Models";
  return (
    <section className="cell models" aria-label={title}>
      <div className="model-card">
        <div className="heading">
          <PageLink title={title} page="Model" open={() => openModels()} />
          <span className="scale" aria-label="Square root scale" {...tip(() => tipOf(OVERVIEW_LABELS[metric] + " by " + title.toLowerCase(), [], SCALE))}>
            <span>Square root scale</span>
            <Icon name="info.circle" size={13} />
          </span>
          <span title={historyRangeTitle(chosen)}>
            <Segments label="Range" items={RECENT_RANGES} value={chosen} onChange={(range) => select({ range })} />
          </span>
        </div>
        <Measures range={range} distribution={distribution} metric={metric} interval={chosen === "24h" ? "hour" : "day"} />
        {distribution.tiers.length ? (
          <Distribution key={chosen} tiers={distribution.tiers} metric={metric} open={key => grouping === "App" ? openModels(undefined, key) : openModels(key)} />
        ) : (
          <div className="empty hint">No usage in this range</div>
        )}
      </div>
    </section>
  );
}

function Measures({ range: { total, trends }, distribution, metric, interval }: {
  range: Range; distribution: OverviewDistribution; metric: OverviewSelection["metric"]; interval: string;
}) {
  const tip = useTip();
  const { input, output, cached, tokens, bytes: [sent, received] } = total;
  const hit = input ? cached / input : null;
  const trend = (values: number[], format: (value: number) => string) =>
    values.some(Boolean) ? `Each bar shows one ${interval}. Peak ${format(Math.max(...values))}.` : undefined;
  const measure = (title: string, value: string, content: Parameters<typeof tipOf>, graph: ReactNode) => {
    const [, digits, unit] = value.match(/^(.*?)([^0-9]*)$/)!;
    return (
      <div className="measure" {...tip(() => tipOf(...content))}>
        <div className="measure-text">
          <span className="measure-label">{title}</span>
          <b>
            {digits || value}
            {digits && <small>{unit}</small>}
          </b>
        </div>
        {graph}
      </div>
    );
  };
  const label = OVERVIEW_LABELS[metric], format = METRICS[metric].text;
  const tokenFigure = measure(
    "Tokens", compact(tokens),
    ["Tokens", [["Input including cache", number(input)], ["Output", number(output)]], trend(trends.tokens, number)],
    <Spark values={trends.tokens} ink={metric === "Data I/O" ? "var(--sky)" : "var(--mauve)"} />,
  );
  return (
    <div className="measures">
      {metric === "Tokens" ? tokenFigure : measure(
        label, format(distribution.amount),
        [label, [["Total", format(distribution.amount)]], trend(distribution.trend, format)],
        <Spark values={distribution.trend} ink="var(--mauve)" />,
      )}
      {metric === "Data I/O" ? tokenFigure : measure(
        "Data", shortBytes(sent + received),
        ["Logged data", [["Sent to models", shortBytes(sent)], ["Received", shortBytes(received)]], trend(trends.data, shortBytes)],
        <Spark values={trends.data} ink="var(--sky)" />,
      )}
      {measure(
        "Cache hit",
        percent(hit, 1),
        [
          "Cache hit",
          [["Cache read", number(cached) + " tokens"], ["Input", number(input) + " tokens"]],
          "Share of input tokens read from cache.",
        ],
        hit !== null && <span className="hit-ring" style={{ "--hit": `${hit * 100}%` } as CSSProperties} />,
      )}
    </div>
  );
}

function Spark({ values, ink }: { values: number[]; ink: string }) {
  const peak = Math.max(0, ...values);
  if (!peak) return null;
  const step = 100 / values.length;
  return (
    <svg viewBox="0 0 100 44" preserveAspectRatio="none" fill={ink} aria-hidden="true">
      {values.map((value, i) => {
        const height = value && Math.max(1, (44 * value) / peak);
        return <rect key={i} x={i * step} y={44 - height} width={step * 0.72} height={height} rx={1} />;
      })}
    </svg>
  );
}

/** Each bar and its label share a column, including when the smallest bars need scrolling. */
function Distribution({ tiers, metric, open }: { tiers: OverviewBand[]; metric: OverviewSelection["metric"]; open: (model: string) => void }) {
  const tip = useTip();
  return (
    <div className="breakdown">
      <div className="stack">
        {tiers.map((tier) => {
          const title = agentName(tier.name) || "Unknown";
          const amount = METRICS[metric].text(tier.amount);
          const share = tierPercentage(tier.share);
          return (
            <button
              key={tier.name}
              className="tier"
              style={{ "--ink": toneColor(tier.tone), "--weight": Math.sqrt(tier.amount) } as CSSProperties}
              aria-label={`Open ${title} in Model. ${amount} ${OVERVIEW_LABELS[metric]}, ${share}`}
              onClick={() => open(tier.model)}
              {...tip(() => tipOf(title, [[OVERVIEW_LABELS[metric], amount], ["Share", share]]))}
            >
              <span className="band" />
              <span className="key">
                <b>{title}</b>
                <span className="amount">{amount}</span>
                <span className="share">{share}</span>
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
