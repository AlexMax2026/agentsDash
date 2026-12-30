import type { ReactNode } from "react";
import { compact, countLabel, dollars, number, percent, shortBytes } from "../../shared/format";
import { cachedShare, costOf } from "../../shared/models";
import type { ModelUsage, Report, SharedUsage, Stats } from "../../shared/types";

interface Total {
  tokens: number;
  input: number;
  output: number;
  cached: number;
  sent: number;
  received: number;
  responses: number;
  usd: number;
  unpriced: number;
  /** Some message counts for several of the models that are added up. */
  joined: boolean;
}

/** `shared` tells what the rows of several models have in common. The sum counts that once. */
function totalOf(rows: Stats[], models: string[] = [], shared: SharedUsage[] = []): Total {
  const sum = (value: (stats: Stats) => number | null | undefined) =>
    rows.reduce((total, stats) => total + (value(stats) ?? 0), 0);
  const twice = [0, 0];
  for (const turn of shared) {
    const times = turn.models.filter((model) => models.includes(model)).length - 1;
    if (times > 0) turn.bytes.forEach((bytes, i) => (twice[i] += times * bytes));
  }
  const responses = sum((stats) => stats.responses);
  return {
    tokens: sum((stats) => stats.tokens),
    input: sum((stats) => stats.input),
    output: sum((stats) => stats.output),
    cached: sum((stats) => stats.cached),
    sent: sum((stats) => stats.sent) - twice[0],
    received: sum((stats) => stats.received) - twice[1],
    responses,
    usd: sum(costOf),
    unpriced: responses - sum((stats) => stats.estimate?.priced),
    joined: twice.some((bytes) => bytes > 0),
  };
}

/** Totals of the range. A search narrows them to its models. */
export function Figures({ report, found, small }: {
  report: Report;
  found: ModelUsage[] | null;
  small: boolean;
}) {
  const total = found
    ? totalOf(found.map(({ stats }) => stats), found.map(({ name }) => name), report.shared ?? [])
    : totalOf([report.total]);
  const hit = cachedShare(total);
  return (
    <div className={small ? "figures small" : "figures"}>
      <Figure
        name="Tokens"
        value={compact(total.tokens)}
        title={`↑ ${number(total.input)} input tokens, cache included. ↓ ${number(total.output)} output tokens.`}
      >
        ↑ {compact(total.input)} ↓ {compact(total.output)}
      </Figure>
      <Figure
        name="Data"
        value={shortBytes(total.sent + total.received)}
        title={`Logged content. ↑ ${brief(total.sent)} to the models, ↓ ${brief(total.received)} from the models.`
          + (total.joined ? " One message can count for several models. Totals count it once." : "")}
      >
        ↑ {brief(total.sent)} ↓ {brief(total.received)}
      </Figure>
      <Figure name="Cache hit" value={percent(hit, 1)} title="Share of input tokens that the models read from their cache">
        <span className="meter"><i style={{ width: percent(hit ?? 0, 2) }} /></span>
      </Figure>
      <Figure
        name="Cost"
        value={total.usd > 0 || !total.responses ? dollars(total.usd) : "—"}
        title={"Estimated at public or custom API rates. Excludes subscription fees."
          + (total.unpriced ? ` Left out: ${countLabel(total.unpriced, "response")} without a price or token details.` : "")
          + (!found && report.unitemized ? ` Not included: ${dollars(report.unitemized.usd)} that Claude Code did not itemize.` : "")}
      >
        {compact(total.responses)} requests
      </Figure>
    </div>
  );
}

function Figure({ name, value, title, children }: { name: string; value: string; title: string; children: ReactNode }) {
  const [, digits, unit] = value.match(/^(.*?)([^0-9]*)$/)!;
  return (
    <div title={title}>
      <span className="name">{name}</span>
      <b>
        {digits || value}
        {digits && <small>{unit}</small>}
      </b>
      <span className="split">{children}</span>
    </div>
  );
}

/** Two amounts share a narrow line, so there are no decimals from 10 up. */
const brief = (bytes: number) => shortBytes(bytes).replace(/(\d\d)\.\d+/, "$1");
