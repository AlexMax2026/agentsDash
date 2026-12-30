import { useState, type CSSProperties, type ReactNode } from "react";
import { Caption, Segments } from "../../shared/components/Controls";
import { clockTime, compact, countLabel, dollars, minutes, percent } from "../../shared/format";
import { cachedShare, costOf } from "../../shared/models";
import { shortModelName } from "../../shared/rules";
import type { SessionRow, Stats } from "../../shared/types";
import { agentMinutes, LEAST_SEGMENT, NAMED_SUBAGENTS, share, subagentName, without, type Family } from "./family";

export function SplitBand({ family, selected, onOpen, onRest }: {
  family: Family;
  selected: SessionRow;
  onOpen: (row: SessionRow) => void;
  onRest: () => void;
}) {
  const { root, subagents, stats } = family;
  const total = stats.tokens ?? 0;
  const subagent = selected !== root;
  const named = subagents.slice(0, NAMED_SUBAGENTS).filter((row) => share(row.stats.tokens, total) >= LEAST_SEGMENT);
  const rest = subagents.slice(named.length);
  const restTokens = rest.reduce((sum, row) => sum + (row.stats.tokens ?? 0), 0);
  const main = root.stats;
  const subs = { ...without(stats, main), minutes: agentMinutes(family).rest };
  const segment = (key: string, label: string, value: number, color: string, help: string, open: () => void, lit = false) => (
    <button key={key} className={lit ? "lit" : ""} style={{ "--c": color, flexGrow: value } as CSSProperties} title={help}
      aria-label={label} onClick={open} />
  );
  const help = (name: string, part: Stats) =>
    `${name} · ${compact(part.tokens, 4)} · ${percent(share(part.tokens, total), 1)} · ${dollars(costOf(part))}`;
  const part = (color: string, name: string, used: Stats, bars: ReactNode) => (
    <div className="part">
      <div>
        <i className="dot" style={{ background: color }} /><b>{name}</b>
        <span className="hint">{dollars(costOf(used))} · {countLabel(used.responses, "model call")} · {minutes(used.minutes)}</span>
      </div>
      <div className="track">
        <div style={{ width: 100 * share(used.tokens, total) + "%" }}>{bars}</div>
      </div>
      <b>{compact(used.tokens, 4)}</b>
      <span className="secondary">{percent(share(used.tokens, total), 1)}</span>
    </div>
  );
  const agent = (r: SessionRow) => segment(r.thread, subagentName(r), r.stats.tokens ?? 0,
    "var(--sub)", help(subagentName(r), r.stats), () => onOpen(r), r === selected);
  return (
    <div className="split digits">
      {part("var(--main)", "Main agent", main,
        segment("main", "Main agent", main.tokens ?? 0, "var(--main)", help("Main agent", main), () => onOpen(root)))}
      {subagent
        ? part("var(--sub)", `This subagent · #${subagents.indexOf(selected) + 1} of ${subagents.length}`, selected.stats, agent(selected))
        : part("var(--sub)", countLabel(subagents.length, "subagent"), subs, <>
            {named.map(agent)}
            {rest.length > 0 && segment("rest", "Show all subagents", restTokens, "var(--sub-rest)",
              `${countLabel(rest.length, "smaller subagent")} · ${compact(restTokens, 4)} · ${percent(share(restTokens, total), 1)}`, onRest)}
          </>)}
    </div>
  );
}

export function SubagentTable({ family, all, onAll, onOpen }: {
  family: Family;
  all: boolean;
  onAll: (all: boolean) => void;
  onOpen: (row: SessionRow) => void;
}) {
  const [order, setOrder] = useState<"tokens" | "start">("tokens");
  const { subagents, stats } = family;
  const total = stats.tokens ?? 0;
  const sorted = order === "tokens" ? subagents : [...subagents].sort((a, b) => (a.stats.first ?? 0) - (b.stats.first ?? 0));
  const shown = all ? sorted : sorted.slice(0, NAMED_SUBAGENTS);
  const hidden = sorted.slice(shown.length);
  const largest = Math.max(1, ...subagents.map((row) => row.stats.tokens ?? 0));
  const rest = without(stats, family.root.stats);
  const first = stats.first ?? 0;
  const width = Math.max(1, (stats.last ?? first) - first);
  const at = (ms: number | null) => (100 * ((ms ?? first) - first)) / width;
  return (
    <>
      <div className="hairline" />
      <div className="line section-bar subagents-table">
        <Caption icon="point.3.connected.trianglepath.dotted" title="Subagents" />
        <span className="hint digits cut">
          {countLabel(subagents.length, "subagent")} · {compact(rest.tokens, 4)} · {dollars(costOf(rest))}
        </span>
        <span className="spacer" />
        <Segments label="Order" items={[["tokens", "Tokens"], ["start", "Started"]] as const} value={order} onChange={setOrder} />
      </div>
      <div className="hairline" />
      <div className="agents digits">
        <div className="agent head">
          <span>Subagent</span>
          <span className="axis">
            {[0, 0.5, 1].map((k) => <span key={k}>{clockTime(first + k * width, false)}</span>)}
          </span>
          <span>Tokens</span>
          <span>Token hit rate</span>
          <span>Share of session</span>
          <span>Cost</span>
        </div>
        {shown.map((row) => {
          const { first: start, last, tokens } = row.stats;
          return (
            <button key={row.thread} className="agent" title={subagentName(row) + " · open this subagent"} onClick={() => onOpen(row)}>
              <span className="stack">
                <span className="name cut">{subagentName(row)}</span>
                <span className="hint cut" title={row.thread}>
                  {[shortModelName(row.model), `${clockTime(start, false)} – ${clockTime(last, false)}`].join(" · ")}
                </span>
              </span>
              <span className="lane" title={`Worked ${clockTime(start, false)} – ${clockTime(last, false)}`}>
                <i style={{ left: `${at(start)}%`, width: `${Math.max(0.6, at(last) - at(start))}%` }} />
              </span>
              <span className="amount">{compact(tokens, 4)}</span>
              <span>{percent(cachedShare(row.stats), 1)}</span>
              <span className="share">
                <span className="bar"><i style={{ width: `${(100 * (tokens ?? 0)) / largest}%` }} /></span>
                <span>{percent(share(tokens, total), 1)}</span>
              </span>
              <span>{dollars(costOf(row.stats))}</span>
            </button>
          );
        })}
        {subagents.length > NAMED_SUBAGENTS && (
          <div className="line agents-foot hint">
            {!all && `${countLabel(hidden.length, "more subagent")} · ${compact(hidden.reduce((sum, row) => sum + (row.stats.tokens ?? 0), 0), 4)}`}
            <span className="spacer" />
            <button className="aqua" onClick={() => onAll(!all)}>
              {all ? `Show the ${NAMED_SUBAGENTS} largest` : `Show all ${subagents.length}`}
            </button>
          </div>
        )}
      </div>
    </>
  );
}
