import { AgentLogo } from "../../shared/components/AgentLogo";
import { Blank } from "../../shared/components/Blank";
import { Caption, Tag } from "../../shared/components/Controls";
import { Pager } from "../../shared/components/Pager";
import { clockTime, compact, countLabel, minutes, number, shortBytes, stamp } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { agentName, shortModelName } from "../../shared/rules";
import { selectSessionColumn, SESSION_COLUMNS, sessionHelp, sessionId, sessionOwner, sessionStatus } from "../../shared/sessions";
import { useApp } from "../../shared/state";
import { stateTint } from "../../shared/status";
import type { SessionRow } from "../../shared/types";

const SORTED_BY: Record<string, string> = {
  tokens: "total input and output tokens",
  bytes: "total sent and received bytes",
};

export function SessionTable({ rows, count, offset, onTurn, onOpen, onBrowse }: {
  rows: SessionRow[];
  count: number;
  offset: number;
  onTurn: (offset: number) => void;
  onOpen: (row: SessionRow) => void;
  onBrowse: () => void;
}) {
  const { updateView, view: { sessionOrder: order } } = useApp();
  return (
    <section className="day-sessions">
      <div className="bar">
        <Caption icon="point.3.connected.trianglepath.dotted" title="Sessions" count={count} />
        <span className="spacer" />
        <span className="hint">Select a session to open its call chain</span>
      </div>
      <div className="hairline" />
      <div className="session-line heads">
        {SESSION_COLUMNS.map(([column, title]) => {
          const next = selectSessionColumn(order, column);
          const sorted = order.column === column;
          return (
            <button
              key={column}
              className={sorted ? "aqua" : undefined}
              aria-pressed={sorted}
              title={`Sort by ${SORTED_BY[column] ?? title.toLowerCase()} in ${next.ascending ? "ascending" : "descending"} order`}
              onClick={() => {
                onTurn(0);
                updateView({ sessionOrder: next });
              }}
            >
              {title}
              <Icon name={!sorted ? "chevron.up.chevron.down" : order.ascending ? "chevron.up" : "chevron.down"} size={11} />
            </button>
          );
        })}
      </div>
      <div className="hairline" />
      {rows.map((row) => <SessionLine key={sessionId(row)} row={row} onOpen={() => onOpen(row)} />)}
      {!rows.length && (
        <Blank icon="magnifyingglass" title="No matching sessions" reason="Try a different time range, status or filter." />
      )}
      <Pager count={count} offset={offset} onTurn={onTurn} />
      <div className="line foot">
        <span className="hint cut">
          {"Logged content only  ·  ↑ toward model  ↓ from model  ·  Status inferred from recent events"}
        </span>
        <span className="spacer" />
        <button className="aqua" onClick={onBrowse}>Browse sessions  ›</button>
      </div>
    </section>
  );
}

function SessionLine({ row, onOpen }: { row: SessionRow; onOpen: () => void }) {
  const { computers } = useApp();
  const { app, lastKind, lastStatusTime, model, parent, project, stats } = row;
  const owner = sessionOwner(row, computers);
  const measured = stats.input !== null || stats.output !== null;
  const amount = (label: string, value: string) => (
    <span>
      <span className="hint">{label}</span>
      <b>{value}</b>
    </span>
  );
  return (
    <button className="session-line digits" title={sessionHelp(row)} onClick={onOpen}>
      <span className="who">
        <AgentLogo app={app} size={24} />
        <span>
          <strong className="cut">
            {parent && (
              <span className="secondary" role="img" aria-label="Subagent">
                <Icon name="arrow.turn.down.right" size={11} />
              </span>
            )}
            {row.title || project || agentName(app)}
          </strong>
          <span className="hint cut">
            {[owner, project && agentName(app), shortModelName(model)].filter(Boolean).join("  ·  ")}
          </span>
        </span>
      </span>
      <span title={["Latest event", lastKind, stamp(lastStatusTime)].filter(Boolean).join(" · ")}>
        <Tag tint={stateTint(row)}>{sessionStatus(row)}</Tag>
        <span className="hint">{countLabel(stats.responses, "response")}</span>
      </span>
      <span title={stamp(stats.last)}>
        <span>{clockTime(stats.last)}</span>
        <span className="hint">
          From {clockTime(stats.first, false)} · {minutes(stats.minutes)}
        </span>
      </span>
      <span title={`Input ${number(stats.input)} · Output ${number(stats.output)} · Total ${number(stats.tokens)} tokens`}>
        {measured ? (
          <>
            {amount("In", compact(stats.input, 4))}
            {amount("Out", compact(stats.output, 4))}
          </>
        ) : (
          amount("Total", compact(stats.tokens, 4))
        )}
      </span>
      <span title={`Total logged content · ${number(stats.bytes)} bytes`}>
        {amount("↑", shortBytes(stats.bytes === null ? null : stats.sent))}
        {amount("↓", shortBytes(stats.bytes === null ? null : stats.received))}
      </span>
      <Icon name="chevron.right" size={11} className="secondary" />
    </button>
  );
}
