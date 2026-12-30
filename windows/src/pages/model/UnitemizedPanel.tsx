import { PeriodBars } from "../../shared/components/PeriodBars";
import { ModelName, SeriesMark } from "../../shared/components/SeriesMark";
import { briefDay, compact, dateSpan, dollars, number, percent } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { familyLogoUrl, toneColor } from "../../shared/logos";
import { unitemizedTotals } from "../../shared/models";
import { highestPeriod, type Periods } from "../../shared/periods";
import { AGENTS, modelInfo } from "../../shared/rules";
import type { Unitemized } from "../../shared/types";
import { Facts, Panel, Parts, Section, TokenMakeup } from "./parts";

const INK = "var(--secondary-ink)";
const REASONS = [
  ["arrow.down.and.line.horizontal.and.arrow.up", "Compactions", " of long sessions"],
  ["clock", "Requests in the background", ", for example to search the web"],
  ["text.alignleft", "Answers without a final count", " in the log"],
] as const;

/**
 * What Claude Code counted in its runs and did not itemize. It belongs to no response, so there is no agent, effort,
 * session or time of it to show.
 */
export function UnitemizedPanel({ usage, periods, close }: { usage: Unitemized; periods: Periods; close: () => void }) {
  const { tokens, cached, share, coverage } = unitemizedTotals(usage);
  const claude = toneColor(AGENTS["Claude Code"].tone);
  const most = Math.max(0, ...usage.models.map(({ usd }) => usd ?? 0));
  const { bars } = periods;
  return (
    <Panel title="Details" close={close}>
      <section className="identity">
        <div className="name">
          <SeriesMark logo={familyLogoUrl("Claude")} color={INK} />
          <b>Not itemized</b>
        </div>
        <span className="secondary">
          Claude Code · {dateSpan(bars[0][0], bars[bars.length - 1][1] - 1)} · Counted since {briefDay(usage.since)}
        </span>
        <Facts
          facts={[
            ["Tokens", compact(tokens, 4), number(tokens) + " tokens"],
            [
              "Est. cost",
              dollars(usage.usd),
              coverage + (usage.searchUsd ? ` ${dollars(usage.searchUsd)} of it for web searches, at $10 per 1,000.` : ""),
            ],
            ["Runs", number(usage.runs), "Runs of Claude Code that ended in this range and counted more than their logs list"],
            ["Web searches", number(usage.searches), "Searches that Claude Code counted and its logs do not list"],
          ]}
        />
      </section>
      {share != null && (
        <Section title="Share of Claude Code" note={percent(share, 1) + " of the cost"}>
          <Parts
            parts={[
              {
                name: "Itemized",
                value: usage.itemized,
                amount: dollars(usage.itemized),
                color: claude,
                title: "Responses of Claude Code",
              },
              {
                name: "Not itemized",
                value: usage.usd!,
                amount: dollars(usage.usd),
                color: INK,
                title: "In none of the totals of this page",
              },
            ]}
          />
        </Section>
      )}
      <Section title="Usage sources">
        {REASONS.map(([icon, name, rest]) => (
          <div key={name} className="line reason">
            <Icon name={icon} size={15} weight={1.3} />
            <span className="secondary"><b>{name}</b>{rest}</span>
          </div>
        ))}
        <span className="secondary">
          Claude Code counts them in the total of a run, but keeps no record of each. The total comes when the run ends, so it
          counts on that day.
        </span>
      </Section>
      <Section title={periods.title} note={highestPeriod(periods, usage.bars)}>
        <PeriodBars periods={periods} values={usage.bars} peak={Math.max(0, ...usage.bars)} name="Not itemized" color={INK} />
      </Section>
      <Section title="Models">
        <div className="breakdown">
          {usage.models.map(({ name, tokens: amount, usd }) => (
            <div key={name}>
              <ModelName id={name} />
              <span className="bar">
                {usd ? <i style={{ width: percent(usd / most, 1), background: toneColor(modelInfo(name).tone) }} /> : null}
              </span>
              <span className="secondary" title={number(amount) + " tokens"}>{compact(amount)}</span>
              <span className={usd == null ? "secondary" : ""}>{dollars(usd)}</span>
            </div>
          ))}
        </div>
      </Section>
      <Section title="Token makeup" note={cached == null ? "" : percent(cached, 1) + " of input cached"}>
        <TokenMakeup
          reads={usage.tokens.read}
          writes={usage.tokens.write}
          fresh={usage.tokens.new}
          output={usage.tokens.output}
          tone="neutral"
        />
      </Section>
    </Panel>
  );
}
