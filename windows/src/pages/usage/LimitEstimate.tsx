import { countLabel, fixed } from "../../shared/format";
import type { Computer, UsageAgent, UsageLimit } from "../../shared/types";
import { amountOf, amountText, groupsOf, moment, planName, type Amount, type Unit } from "./limits";

function Pair({ label, value }: { label: string; value: string }) {
  return (
    <div className="pair">
      <span className="secondary cut" title={label}>{label}</span>
      <span className="digits cut" title={value}>{value}</span>
    </div>
  );
}

function EstimateAmount({ size, unit, atLeast }: { size: Amount; unit: Unit; atLeast?: string }) {
  const tokens = unit === "tokens";
  const other = tokens ? amountText(size, "cost") : amountText(size, "tokens") + " tokens";
  return (
    <>
      <div className="big digits">
        {atLeast ? "≥" : "≈"} {amountText(size, unit)}
        {tokens && <span className="secondary">tokens</span>}
        <span className="secondary equivalent">·&nbsp; {other}</span>
      </div>
      {atLeast && <div className="hint gold explain">At least. {atLeast}</div>}
      <Pair label="Per 1%" value={amountText({ tokens: size.tokens / 100, usd: size.usd / 100 }, unit)} />
    </>
  );
}

function Split({ computers, parts, unit }: { computers: Computer[]; parts: UsageLimit["split"]; unit: Unit }) {
  if (!parts) return null;
  const names = computers.map(({ name }) => name).join(" · ");
  // A computer whose account is unknown is not among the parts.
  const amounts = computers.map(({ id }) => {
    const part = parts.find(({ computer }) => computer === id);
    return part ? amountText(part, unit) : "—";
  }).join(" · ");
  return (
    <div className="pair by-computer">
      <span className="secondary cut" title={names}>{names}</span>
      <span className="digits">{amounts}</span>
    </div>
  );
}

/** The estimate and reference amounts have different scopes, even when the plan was restored. */
export function LimitEstimate({ agent, unit, computers, noMatch }: {
  agent: UsageAgent;
  unit: Unit;
  /** Every known computer, or none while this one is alone. */
  computers: Computer[];
  noMatch?: string;
}) {
  const { main, some } = groupsOf(agent);
  const limit = main.findLast((l) => l.current);
  const { app, plan, change, historyMedian, trailing, lastEstimate: last } = agent;
  const split = <Split computers={computers} parts={limit?.split} unit={unit} />;
  const counted = computers.length > 1 ? computers.map(({ name }) => name).join(" or ") : null;
  if (limit && (limit.plan !== plan || (!plan && !trailing))) {
    return (
      <div className="limit-estimate">
        <div className="calibration">Plan unknown</div>
        <div className="hint explain">Usage is saved. Estimates will resume once the plan is known.</div>
        {split}
      </div>
    );
  }
  if (!limit && !trailing?.size && last) {
    return (
      <div className="limit-estimate">
        <EstimateAmount size={last} unit={unit} atLeast={last.atLeast} />
        <Pair label="Last estimate" value={moment(last.time)} />
      </div>
    );
  }
  if (!trailing || (!trailing.size && !limit && !agent.left.some((l) => l.main))) {
    return <div className="limit-estimate"><div className="hint explain">Waiting for a current 7d reading.</div></div>;
  }
  const { size, used, needed } = trailing;
  const changed = change && change.before !== change.after && change.at >= trailing.start;
  const since = changed ? "Used since change" : "Used in last 3d";
  const median = historyMedian && (
    <Pair label={historyMedian.count > 1 ? "Median · " + historyMedian.count + " periods" : "Last period"}
      value={amountText(historyMedian, unit)} />
  );
  if (!size) {
    const previous = change && main.findLast((l) => l.endsAtChange && l.end === change.at);
    return (
      <div className="limit-estimate">
        {change?.blocked || (limit?.used ?? 0) >= 100 ? (
          <>
            <div className="calibration">No quota left</div>
            <div className="hint explain">Estimation starts after the next reset.</div>
          </>
        ) : used >= needed ? (
          <>
            <div className="calibration">Waiting for usage</div>
            <div className="hint explain">
              {noMatch ? noMatch + "." : counted ? `No matching tokens on ${counted}.` : "No matching tokens."}
            </div>
          </>
        ) : (
          <>
            <div className="calibration">Calibrating…</div>
            <Pair label={since} value={fixed(used, 1, 0) + "% / " + needed + "%"} />
            <div className="meter" role="progressbar" aria-label="Usage needed for estimate"
              aria-valuenow={used} aria-valuemin={0} aria-valuemax={needed}>
              <i style={{ width: used * 100 / needed + "%" }} />
            </div>
            <Pair label={unit === "tokens" ? "Tokens used" : "At API prices"} value={amountText(trailing, unit)} />
            {last && (
              <div className="pair" style={{ flexWrap: "wrap", rowGap: 0 }}>
                <span className="secondary">Last estimate</span>
                <span className="digits" style={{ maxWidth: "none", marginLeft: "auto" }}>
                  {last.atLeast ? "≥" : "≈"} {amountText(last, unit)} · {moment(last.time)}
                </span>
              </div>
            )}
          </>
        )}
        {median}
        {previous?.plan && previous.size && (
          <>
            <div className="hairline" />
            <Pair label={previous.plan === plan ? "Before adjustment" : "Previous plan"} value={planName(app, previous.plan)} />
            <Pair label="Past 7d estimate" value={(previous.atLeast ? "≥ " : "≈ ") + amountText(previous.size, unit)} />
          </>
        )}
        {split}
      </div>
    );
  }
  const part = some.findLast((l) => l.current && l.plan === plan && l.size);
  const usage = unit === "tokens" ? amountText(trailing, unit) : "$" + fixed(trailing.usd, 2);
  return (
    <div className="limit-estimate">
      <EstimateAmount size={size} unit={unit} atLeast={trailing.atLeast} />
      {part?.size && <Pair label={part.models + " alone"} value={(part.atLeast ? "≥ " : "≈ ") + amountText(part.size, unit)} />}
      {size.range && <Pair label="Range" value={span(size.range.map(([tokens, usd]) => ({ tokens, usd })), unit)} />}
      {median}
      {split}
      <div className="basis">
        <Pair label={changed ? "Since " + moment(change.at) : "Last 72h"}
          value={countLabel(size.readings, "reading") + (size.readings < 3 ? " · rough" : "")} />
        <div className="formula digits" title="Recorded usage divided by the percentage of the limit used">
          {usage} <span>÷</span> {fixed(used, 1, 0)}% <span>{trailing.atLeast ? "≥" : "≈"}</span> <b>{amountText(size, unit)}</b>
        </div>
      </div>
    </div>
  );
}

function span(sizes: Amount[], unit: Unit): string {
  const sorted = [...sizes].sort((a, b) => amountOf(a, unit) - amountOf(b, unit));
  const [low, high] = [sorted[0], sorted[sorted.length - 1]].map((size) => amountText(size, unit));
  return low === high ? low : `${low} – ${high}`;
}
