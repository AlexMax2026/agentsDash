import type { CSSProperties, ReactNode } from "react";
import { PartsBar } from "../../shared/components/PartsBar";
import { PeriodBars } from "../../shared/components/PeriodBars";
import { ModelName } from "../../shared/components/SeriesMark";
import { briefDay, compact, countLabel, dollars, number, percent } from "../../shared/format";
import { useHeat } from "../../shared/heat";
import { toneColor } from "../../shared/logos";
import {
  cachedShare,
  costOf,
  costPerResponse,
  outputPerMinute,
  outputPerResponse,
  tokenRate,
  tokensPerResponse,
} from "../../shared/models";
import type { Periods } from "../../shared/periods";
import { modelInfo, shortModelName } from "../../shared/rules";
import type { ModelUsage, Stats } from "../../shared/types";

interface Metric {
  name: string;
  value: (stats: Stats) => number | null;
  format: (value: number) => string;
  missing?: string;
}
const TOTALS: Metric[] = [
  { name: "Tokens", value: ({ tokens }) => tokens, format: compact },
  { name: "Est. cost", value: costOf, format: dollars, missing: "Unpriced" },
  { name: "Cost per response", value: costPerResponse, format: dollars, missing: "Unpriced" },
  { name: "Tokens per response", value: tokensPerResponse, format: (value) => compact(Math.round(value), 4) },
  { name: "Output per response", value: outputPerResponse, format: number },
  { name: "Cached input", value: cachedShare, format: (value) => percent(value, 1) },
];
const ACTIVITY: Metric[] = [
  { name: "Responses", value: ({ responses }) => responses, format: number },
  { name: "Sessions", value: ({ threads }) => threads, format: number },
  { name: "First token", value: ({ ttft }) => ttft, format: (value) => number(value) + " ms" },
  { name: "Output rate", value: outputPerMinute, format: tokenRate },
];

export function ModelComparison({ models, periods }: { models: ModelUsage[]; periods: Periods }) {
  const heat = useHeat();
  const tone = ({ name }: ModelUsage) => modelInfo(name).tone;
  const peak = Math.max(0, ...models.flatMap(({ bars }) => bars.map((bar) => bar ?? 0)));
  const row = (name: string, cell: (model: ModelUsage) => ReactNode, kind = "", help?: string) => (
    <div key={name} className={kind} title={help}>
      <span className="secondary">{name}</span>
      {models.map((model) => <div key={model.name}>{cell(model)}</div>)}
    </div>
  );
  const metric = ({ name, value, format, missing = "Not reported" }: Metric) => {
    const most = Math.max(...models.map(({ stats }) => value(stats) ?? 0));
    return row(name, (model) => {
      const amount = value(model.stats);
      if (amount == null) return <span className="secondary">{missing}</span>;
      return (
        <>
          <b>{format(amount)}</b>
          <span className="meter">
            <i style={{ width: percent(most ? amount / most : 0, 1), background: toneColor(tone(model)) }} />
          </span>
        </>
      );
    });
  };
  const mix = (model: ModelUsage, parts: { name: string; share: number; shade: number; title?: string }[]) => {
    const largest = parts.reduce((a, b) => (a.share >= b.share ? a : b));
    return (
      <>
        <PartsBar
          least={3}
          parts={parts.map(({ name, share, shade, title }) => ({
            name,
            value: share,
            color: heat(tone(model), shade),
            title: [name, percent(share, 1), title].filter(Boolean).join(" · "),
          }))}
        />
        <span className="secondary">{largest.name + (largest.shade ? " " + percent(largest.share) : "")}</span>
      </>
    );
  };
  return (
    <div className="compare" style={{ "--count": models.length } as CSSProperties}>
      {row("", ({ name }) => <ModelName id={name} />, "names")}
      {row(
        periods.title,
        (model) => (
          <PeriodBars
            periods={periods}
            values={model.bars}
            peak={peak}
            name={shortModelName(model.name)}
            color={toneColor(tone(model))}
          />
        ),
        "charts",
        "Selected models share a square root scale.",
      )}
      {row("First seen", ({ firstSeen }) => <b>{firstSeen ? briefDay(firstSeen) : "—"}</b>, "dates")}
      {TOTALS.map(metric)}
      {row(
        "Effort mix",
        (model) =>
          mix(
            model,
            model.efforts.map(({ name, share, shade, stats }) => ({
              name: name || "Not reported",
              share,
              shade,
              title: countLabel(stats.responses, "response"),
            })),
          ),
        "",
        "Share of responses at each effort, from low to max",
      )}
      {row(
        "Agent mix",
        (model) => {
          const [main, sub] = model.matrix.agents;
          if (!(main + sub)) return <span className="secondary">Unpriced</span>;
          return mix(model, [
            { name: "Main", share: main / (main + sub), shade: 6 },
            { name: "Sub", share: sub / (main + sub), shade: 2 },
          ]);
        },
        "",
        "Share of the cost of main sessions and of subagents",
      )}
      {ACTIVITY.map(metric)}
      <p className="secondary">Averages depend on the work given to each model. They do not rank quality.</p>
    </div>
  );
}
