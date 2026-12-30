import { useRef, useState } from "react";
import { AgentLogo } from "../../shared/components/AgentLogo";
import { Sheet } from "../../shared/components/Sheet";
import { clockTime, countLabel, fixed, shortDay, stamp, timeLeft, usedBetween, weekday } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { agentName } from "../../shared/rules";
import type { UsageAgent, UsageChange, UsageLimit } from "../../shared/types";
import type { UsageAxis } from "./axis";
import {
  accountName, amountText, changeDetails, consumed, leftText, limitInk, limitName, moment, planName,
  resetRule, tokenText,
} from "./limits";

export function LimitSummary({ agent, axis: { end, now } }: {
  agent: UsageAgent; axis: UsageAxis;
}) {
  const { account, app, credits, issue, left, plan, signed } = agent;
  const main = left.find((limit) => limit.main);
  const others = left.filter((limit) => !limit.main);
  const models = main?.models ?? "";
  const current = agent.limits.findLast((l) => l.main && l.current);
  const tier = planName(app, plan);
  return (
    <div className="limit-summary">
      <div className="identity">
        <AgentLogo app={app} size={22} />
        <span className="title">{agentName(app)}</span>
        <span className="secondary cut" title={tier}>{tier}</span>
      </div>
      {agent.behind && <span className="hint gold">{agent.behind}</span>}
      {(account || !signed) && (
        <span className="cut hint selectable" title={accountName(account)}>
          {accountName(account)}
        </span>
      )}
      {!signed && <span className="gold">Not signed in now</span>}
      {main ? (
        <>
          <div className="big digits" style={{ color: `var(--${limitInk(main, models)})` }}>
            {leftText(main)}
            <span className="secondary">{`${models.replace(" Models", "")} left`.trim()}</span>
          </div>
          {main.resets !== null && (
            <span className="hint digits" title={stamp(main.resets)}>
              Resets in {timeLeft(main.resets - now)}
              {main.resets > end && " · " + shortDay(new Date(main.resets))}
            </span>
          )}
        </>
      ) : (
        <span className="hint unreported">Not reported since the last reset</span>
      )}
      {agent.change && current && (
        <PlanChange key={agent.change.at} agent={agent} change={agent.change} current={current} now={now} />
      )}
      {others.length > 0 && <div className="hairline" />}
      {others.map((limit) => {
        const { minutes, models: of, resets } = limit;
        return (
          <div
            key={of + minutes}
            className="other digits"
            title={resets === null ? undefined : `Resets ${weekday(resets)} ${clockTime(resets, false)}`}
          >
            <i style={{ background: `var(--${limitInk(limit, models)})` }} />
            <span className="secondary cut">{limitName(limit, models)}</span>
            <span className="spacer" />
            <b>{leftText(limit)}</b>
            {resets !== null && <span className="secondary">{timeLeft(resets - now)}</span>}
          </div>
        );
      })}
      {credits.length > 0 && <Credit credits={credits} />}
      {issue && (
        <span className="label gold" title="Last refresh failed. Showing previous values.">
          <Icon name="exclamationmark.triangle.fill" size={14} />
          <span className="cut">{issue}</span>
        </span>
      )}
    </div>
  );
}

function PlanChange({ agent, change, current, now }: {
  agent: UsageAgent; change: UsageChange; current: UsageLimit; now: number;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const { title, rows: balances, note } = changeDetails(agent.app, change, current);
  const label = [change.action, title, resetRule(change)].filter((v, i, all) => all.indexOf(v) === i).join(" · ");
  const close = () => {
    setOpen(false);
    button.current?.focus({ preventScroll: true });
  };
  const usage: typeof balances = [];
  if (open) {
    // The parts of the computers start at the change. A bar can start before it.
    const total = current.split?.reduce((sum, { tokens, usd }) => ({ tokens: sum.tokens + tokens, usd: sum.usd + usd }),
      { tokens: 0, usd: 0 }) ?? usedBetween(agent.slots, change.at, now);
    usage.push(
      { label: "Used since change", value: fixed(consumed(current), 1, 0) + "%" },
      { label: "Tokens", value: tokenText(total.tokens) },
      { label: "At API prices", value: amountText(total, "cost") },
    );
    if (agent.trailing?.size && change.after) {
      const { tokens, used, size } = agent.trailing;
      const formula = tokenText(tokens) + " ÷ " + fixed(used, 1, 0) + "%";
      usage.push({ label: "Full 7d estimate", value: formula + " ≈ " + tokenText(size.tokens) });
    }
  }
  return (
    <>
      <button ref={button} className="plan-change" aria-haspopup="dialog" aria-label={label} title={label}
        onClick={() => setOpen(true)}>
        <span className="cut">{change.action} · {resetRule(change)}</span>
        <Icon name="chevron.right" size={11} weight={2} />
      </button>
      {open && (
        <Sheet className="plan-detail" label={title} close={close}>
          <div className="head">
            <AgentLogo app={agent.app} size={20} />
            <b>{agentName(agent.app)}</b><span className="spacer" />
            <span className="hint">{moment(change.at)}</span>
          </div>
          <h2>{title}</h2>
          <div className="hint">{note}</div>
          {[balances, usage].map((group, i) => (
            <div className="change-group" key={i}>
              {group.map(({ label, value }) => (
                <div className="pair" key={label}>
                  <span className="secondary">{label}</span><span className="digits">{value}</span>
                </div>
              ))}
            </div>
          ))}
          <button className="command" autoFocus onClick={close}>Done</button>
        </Sheet>
      )}
    </>
  );
}

function Credit({ credits }: { credits: UsageAgent["credits"] }) {
  const ends = credits.flatMap(({ expires }) => expires ?? []).sort((a, b) => a - b).at(0);
  return (
    <span className="label gold credit" title={"You can use it once." + (ends ? ` It ends ${stamp(ends)}.` : "")}>
      <Icon name="ticket" size={14} weight={1.3} />
      {countLabel(credits.length, credits[0].title.toLowerCase())}
      {ends && " · until " + weekday(ends)}
    </span>
  );
}
