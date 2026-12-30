import { useLayoutEffect, useRef } from "react";
import { AgentLogo } from "../../shared/components/AgentLogo";
import { dollars, shortDay } from "../../shared/format";
import { agentName } from "../../shared/rules";
import type { LimitsReport, UsagePast } from "../../shared/types";
import { accountName, amountOf, moment, planName, tokenText, usedText, type Unit } from "./limits";

/** Every weekly limit that is known, newest first. */
export function LimitTable({ report: { agents, past }, unit, rows, all, toggle }: {
  report: LimitsReport; unit: Unit; rows: UsagePast[]; all: boolean; toggle: () => void;
}) {
  const heading = useRef<HTMLDivElement>(null);
  const last = useRef(all);
  useLayoutEffect(() => {
    if (last.current !== all) heading.current?.scrollIntoView({ block: "nearest" });
    last.current = all;
  }, [all]);
  const folded = past.length - rows.length;
  const most = Math.max(0, ...rows.map(({ size }) => (size ? amountOf(size, unit) : 0)));
  // Only an agent with several accounts has to say which one a limit belongs to.
  const keys = new Map<string, Set<string>>();
  for (const { app, key } of [...agents, ...past]) {
    if (!keys.has(app)) keys.set(app, new Set());
    keys.get(app)!.add(key);
  }
  return (
    <div className="past" data-unit={unit}>
      <div className="past-heading" ref={heading}>
        <div className="title">7d limit history</div>
        <span className="hint">{all ? "All plans" : "Current plans"}</span>
        {(all || folded > 0) && (
          <button className="aqua" aria-expanded={all} onClick={toggle}>
            {all ? "Current plans only" : `Show all plans (+${folded})`}
          </button>
        )}
      </div>
      <table>
        <thead>
          <tr>
            {["Agent", "Plan", "Period", "Used", "Tokens used", "Limit (tokens)", "Limit ($)"].map((name) => (
              <th key={name} title={name === "Used" ? "Usage within this part of the period" : undefined}>{name}</th>
            ))}
            <th aria-hidden="true" />
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            const { account, app, current, end, key, plan, size, start, tokens, used } = row;
            const name = agentName(app) + (keys.get(app)!.size > 1 ? " · " + accountName(account) : "");
            const label = planName(app, plan);
            const least = row.atLeast ? "≥ " : "";
            return (
              <tr key={`${app}|${key}|${start}`} data-previous={!current && !row.comparable ? "" : undefined}>
                <td title={name}>
                  <AgentLogo app={app} size={16} />
                  {name}
                </td>
                <td title={label}>{label}</td>
                <td title={moment(start) + " – " + (current ? "now" : moment(end))}>
                  {current ? moment(start) : shortDay(new Date(start))} – {current ? "now" : shortDay(new Date(end))}
                </td>
                <td>{usedText(used)}</td>
                <td>{tokenText(tokens)}</td>
                <td title={row.atLeast && "At least. " + row.atLeast}>
                  {size ? least + tokenText(size.tokens) : "—"}
                </td>
                <td title={row.atLeast && "At least. " + row.atLeast}>{size ? least + dollars(size.usd) : "—"}</td>
                <td>{size && amountOf(size, unit) > 0 && <i style={{ width: `${(100 * amountOf(size, unit)) / most}%` }} />}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
