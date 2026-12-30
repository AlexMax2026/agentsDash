import { number } from "../format";
import type { EventUsage, TokenParts } from "../types";
import { Tag } from "./Controls";

const dim = (tint: string) => `color-mix(in srgb, var(--${tint}) 55%, transparent)`;

export function TokenBreakdown({ usage, parts, measured }: {
  usage: EventUsage;
  parts: TokenParts;
  /** Whether the log tells the total or it is a sum. Null when neither is worth a word. */
  measured?: boolean | null;
}) {
  const { inconsistent, other, uncached } = parts;
  return (
    <>
      <div className="token-total">
        <b className="selectable">{number(usage.total)}</b>
        <span className="secondary">tokens</span>
        <span className="spacer" />
        {inconsistent ? (
          <Tag tint="var(--gold)">Check totals</Tag>
        ) : (
          measured != null &&
          usage.total != null && (
            <Tag tint={measured ? "var(--aqua)" : "var(--secondary-ink)"}>{measured ? "Recorded" : "Calculated"}</Tag>
          )
        )}
      </div>
      <div className="token-grid">
        <Column
          label="Input"
          total={usage.input}
          adds={!inconsistent}
          shares={[
            ["Cached", usage.read, "var(--mauve)"],
            ["Uncached", uncached, dim("mauve")],
            ["Cache write", usage.write, "var(--peach)"],
          ]}
        />
        <Column
          label="Output"
          total={usage.output}
          adds={!inconsistent}
          shares={[
            ["Reasoning", usage.reasoning, "var(--aqua)"],
            ["Other", other, dim("aqua")],
          ]}
        />
      </div>
      {inconsistent && <span className="hint">The reported components disagree. Unverified differences are omitted.</span>}
    </>
  );
}

function Column({ label, total, adds, shares }: {
  label: string;
  total: number | null | undefined;
  /** Whether the shares are known to add up to the total. */
  adds: boolean;
  shares: [string, number | null | undefined, string][];
}) {
  const full = adds && Boolean(total) && shares.every(([, value]) => value != null);
  return (
    <div className="token-column">
      <div>
        <span className="secondary">{label}</span>
        <span className="spacer" />
        <strong>{number(total)}</strong>
      </div>
      <div className="token-track">
        {full && shares.map(([name, value, color]) => <i key={name} style={{ width: `${(100 * value!) / total!}%`, background: color }} />)}
      </div>
      {shares.map(([name, value, color]) => (
        <div key={name}>
          <i style={{ background: color }} />
          <span className="secondary">{name}</span>
          <span className="spacer" />
          <span>{number(value)}</span>
        </div>
      ))}
    </div>
  );
}
