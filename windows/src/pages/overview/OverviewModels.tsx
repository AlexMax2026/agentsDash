import type { CSSProperties, ReactNode } from "react";
import { ComputerPicker } from "../../shared/components/ComputerPicker";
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
import { useApp } from "../../shared/state";
import type { OverviewReport, TierTokens } from "../../shared/types";
import { PageLink } from "./PageLink";
import { useSelection } from "./selection";

type Range = OverviewReport["usage"]["ranges"][number];
const SCALE =
  "Widths use the square root of each token count, with a minimum width for small values. Percentages show actual shares.";

export function OverviewModels({ ranges }: { ranges: Range[] }) {
  const { openModels } = useApp();
  const tip = useTip();
  const [{ range: chosen }, select] = useSelection();
  const range = ranges[RECENT_RANGES.indexOf(chosen)];
  return (
    <section className="cell models" aria-label="Models">
      <div className="model-card">
        <div className="heading">
          <PageLink title="Models" page="Model" open={() => openModels()} />
          <span className="scale" aria-label="Square root scale" {...tip(() => tipOf("Tokens by model", [], SCALE))}>
            <span>Square root scale</span>
            <Icon name="info.circle" size={13} />
          </span>
          <ComputerPicker />
          <span title={historyRangeTitle(chosen)}>
            <Segments label="Range" items={RECENT_RANGES} value={chosen} onChange={(range) => select({ range })} />
          </span>
        </div>
        <Measures range={range} interval={chosen === "24h" ? "hour" : "day"} />
        {range.tiers.length ? (
          <Distribution key={chosen} tiers={range.tiers} open={openModels} />
        ) : (
          <div className="empty hint">No usage in this range</div>
        )}
      </div>
    </section>
  );
}

function Measures({ range: { total, trends }, interval }: { range: Range; interval: string }) {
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
  return (
    <div className="measures">
      {measure(
        "Tokens",
        compact(tokens),
        ["Tokens", [["Input including cache", number(input)], ["Output", number(output)]], trend(trends.tokens, number)],
        <Spark values={trends.tokens} ink="var(--mauve)" />,
      )}
      {measure(
        "Data",
        shortBytes(sent + received),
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
function Distribution({ tiers, open }: { tiers: TierTokens[]; open: (model: string) => void }) {
  const tip = useTip();
  return (
    <div className="breakdown">
      <div className="stack">
        {tiers.map((tier) => {
          const title = tier.name || "Unknown";
          const tokens = number(tier.tokens);
          const share = tierPercentage(tier.share);
          return (
            <button
              key={tier.name}
              className="tier"
              style={{ "--ink": toneColor(tier.tone), "--weight": Math.sqrt(tier.tokens) } as CSSProperties}
              aria-label={`Open ${title} in Model. ${tokens} tokens, ${share}`}
              onClick={() => open(tier.model)}
              {...tip(() => tipOf(title, [["Tokens", tokens], ["Share of tokens", share]]))}
            >
              <span className="band" />
              <span className="key">
                <b>{title}</b>
                <span className="amount">{compact(tier.tokens)}</span>
                <span className="share">{share}</span>
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
