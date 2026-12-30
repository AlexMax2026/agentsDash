import { AgentLogo } from "../../shared/components/AgentLogo";
import type { TipContent } from "../../shared/components/HoverTip";
import { tipOf, useTip } from "../../shared/components/TipLayer";
import { nameOf } from "../../shared/computers";
import { clockTime, limitPeriod, percent, timeLeft, weekday } from "../../shared/format";
import { AGENT_ORDER, agentName } from "../../shared/rules";
import { useApp } from "../../shared/state";
import type { ClientLimits, Computer, LimitBar, LimitBarItem, OverviewReport } from "../../shared/types";

const INK = { enough: "var(--aqua)", short: "var(--gold)", critical: "var(--danger)" };
const DAY = 86_400_000;
const left = (limit: LimitBarItem) => percent(limit.left);
const joined = (...parts: (string | null)[]) => parts.filter(Boolean).join(" · ");

/** What is left of each subscription. The fill is what is left, and the tick is the time before the reset. */
export function OverviewLimits({ limits, now, others }: {
  limits: Record<string, ClientLimits>; now: number; others?: OverviewReport["otherAccounts"];
}) {
  const { computers, navigate, setUsageFocus } = useApp();
  const accounts = others?.filter(account => nameOf(computers, account.computer)) ?? [];
  const open = (account: typeof accounts[number]) => {
    setUsageFocus(account.app + "|" + account.key);
    navigate("usage");
  };
  return (
    <section className="cell usage" aria-label="Usage">
      <div className="head">
        <span className="title">Usage</span>
        <span className="spacer" />
        <span className="hint">% left</span>
      </div>
      <div className="limits">
        {AGENT_ORDER.map((app) => {
          const bars = limits[app]?.bars ?? [];
          return (
            <div className="limit-row" key={app}>
              <AgentLogo app={app} size={22} named />
              <div className="limit-bars">
                <div>
                  {bars.some(Boolean) ? (
                    bars.map((bar, i) =>
                      bar ? <Bar key={i} app={app} bar={bar} computers={computers} now={now} /> : <div key={i} />,
                    )
                  ) : (
                    <Missing app={app} client={limits[app]} />
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>
      {accounts.length > 0 && (
        <div className="other-accounts">
          {accounts.slice(0, 2).map(account => {
            const resets = account.resetsIn == null ? "" : ", resets in " + timeLeft(account.resetsIn);
            const text = `${agentName(account.app)} on ${nameOf(computers, account.computer)}: ${percent(account.left)} left${resets}`;
            return (
              <button key={account.app} className="cut" title={text} onClick={() => open(account)}>{text}</button>
            );
          })}
          {accounts.length > 2 && <button className="aqua" onClick={() => open(accounts[2])}>+{accounts.length - 2}</button>}
        </div>
      )}
    </section>
  );
}

function Bar({ app, bar, computers, now }: { app: string; bar: LimitBar; computers: Computer[]; now: number }) {
  const shown = bar.limits[bar.least];
  return (
    <div className="limit" {...useTip()(() => describe(app, bar, computers, now))}>
      <div className="limit-head">
        <span>{bar.name ?? limitPeriod(shown.minutes)}</span>
        <span>{left(shown)}</span>
      </div>
      <div className={shown.rest === null ? "track" : "track timed"}>
        {/* The last percent stays visible. */}
        <i style={{ width: shown.left && `max(4px, ${shown.left * 100}%)`, background: INK[shown.state] }} />
        {shown.rest !== null && <u style={{ left: `${shown.rest * 100}%` }} />}
      </div>
    </div>
  );
}

// One limit has all its details, and several have a line each.
function describe(app: string, bar: LimitBar, computers: Computer[], now: number): TipContent {
  const shown = bar.limits[bar.least];
  // A client that does not answer can have told this days ago.
  const day = now - shown.time > DAY ? weekday(shown.time) + " " : "";
  const teller = shown.computer && nameOf(computers, shown.computer);
  const reported: [string, string] = ["Reported at", day + clockTime(shown.time, false) + (teller ? " on " + teller : "")];
  if (bar.limits.length > 1) {
    return tipOf(joined(agentName(app), bar.models), [
      ...bar.limits.map((limit): [string, string] => [
        joined(bar.models === null ? limit.models : null, limitPeriod(limit.minutes)),
        left(limit) + " left" + (limit.resetsIn === null ? "" : ", resets in " + timeLeft(limit.resetsIn)),
      ]),
      reported,
    ]);
  }
  const { emptyIn, resetsIn, rest } = shown;
  const rows: [string, string][] = [["Left", left(shown)]];
  if (resetsIn !== null) rows.push(["Resets in", timeLeft(resetsIn)]);
  if (rest !== null) {
    rows.push([
      "At this pace",
      emptyIn === null ? "lasts until reset" : emptyIn > 0 ? "runs out in " + timeLeft(emptyIn) : "used up by now",
    ]);
  }
  return tipOf(joined(agentName(app), shown.models, limitPeriod(shown.minutes)), [...rows, reported]);
}

function Missing({ app, client }: { app: string; client?: ClientLimits }) {
  // Codex reports with its replies. The others are asked.
  const reason = !client && app !== "Codex" ? `Asking ${agentName(app)}…` : (client?.issue ?? "Not reported");
  return (
    <div className="limit" {...useTip()(() => tipOf(agentName(app), [["Limit", reason]]))}>
      <div className="limit-head secondary">
        <span>–</span>
      </div>
      <div className="unknown" />
    </div>
  );
}
