import { useEffect, useRef, useState, type CSSProperties } from "react";
import { AgentLogo } from "../../shared/components/AgentLogo";
import { Mark, Segments, Tag } from "../../shared/components/Controls";
import { Pager } from "../../shared/components/Pager";
import { clockTime, compact, countLabel, isToday, number, percent, shortDay, stamp } from "../../shared/format";
import { Icon } from "../../shared/icons";
import { usePopup } from "../../shared/popup";
import { selectSessionColumn, SESSION_COLUMNS, sessionHelp, sessionId, sessionOwner, sessionStatus, sessionModel, STATE_FILTERS } from "../../shared/sessions";
import { useApp } from "../../shared/state";
import { stateTint } from "../../shared/status";
import type { Report, SessionRow } from "../../shared/types";
import { sessionName, share, splitHelp, subagentName, type Family } from "./family";

/** The rows of a family that the list shows before "Show all". */
const LISTED = 10;

export function SessionList({ report: { subagentCount, threadCount }, families, offset, onTurn, selected, onSelect }: {
  report: Report;
  families: Family[];
  offset: number;
  onTurn: (offset: number) => void;
  selected?: SessionRow;
  onSelect: (row: SessionRow) => void;
}) {
  const { updateView, view: { sessionOrder, sessionState } } = useApp();
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set());
  const [complete, setComplete] = useState<ReadonlySet<string>>(new Set());
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current!.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "nearest" });
  }, []);
  const shown = JSON.stringify([offset, sessionOrder, sessionState]);
  const last = useRef(shown);
  useEffect(() => {
    if (last.current !== shown) list.current!.scrollTop = 0;
    last.current = shown;
  }, [shown]);

  const fold = (ids: string[], open: boolean) => {
    const next = new Set(unfolded);
    for (const id of ids) {
      if (open) next.add(id);
      else next.delete(id);
    }
    setUnfolded(next);
  };
  const item = (row: SessionRow, family: Family, subagent?: "last" | "between") => (
    <SessionItem key={sessionId(row)} row={row} family={family} subagent={subagent} selected={row === selected}
      onSelect={() => onSelect(row)} />
  );

  return (
    <aside className="explorer">
      <div className="explorer-head">
        <span className="line digits">
          <b>{countLabel(threadCount, "session")}</b>
          {subagentCount ? <span className="hint count">· {countLabel(subagentCount, "subagent")}</span> : null}
        </span>
        <ListMenu
          families={families.filter(({ subagents }) => subagents.length).map(({ id }) => id)}
          unfolded={unfolded}
          onFold={fold}
        />
      </div>
      <Segments
        label="Status"
        items={STATE_FILTERS.map((state) => [state, state || "All"])}
        value={sessionState}
        onChange={(state) => updateView({ sessionState: state })}
      />
      <div className="hairline" />
      <div className="session-list digits" ref={list}>
        {families.map((family) => {
          const { root, id, subagents } = family;
          const open = unfolded.has(id);
          const all = complete.has(id);
          const visible = open ? (all ? subagents : subagents.slice(0, LISTED)) : subagents.filter((row) => row === selected);
          if (open && selected && !visible.includes(selected) && subagents.includes(selected)) visible.push(selected);
          const hidden = open ? subagents.length - visible.length : 0;
          return (
            <div key={id}>
              {item(root, family)}
              {subagents.length > 0 && (
                <Fold family={family} shown={visible.length} open={open} onClick={() => fold([id], !open)} />
              )}
              {visible.map((row, i) => item(row, family, i === visible.length - 1 && !hidden ? "last" : "between"))}
              {hidden > 0 && (
                <button className="more-row hint" onClick={() => setComplete(new Set(complete).add(id))}>
                  <i className="branch" />
                  {countLabel(hidden, "more subagent")} · {compact(hiddenTokens(subagents, visible), 4)}
                  <span className="spacer" />
                  <span className="aqua">Show all</span>
                </button>
              )}
            </div>
          );
        })}
        <Pager count={threadCount} offset={offset} onTurn={onTurn} />
      </div>
    </aside>
  );
}

const hiddenTokens = (all: SessionRow[], visible: SessionRow[]) =>
  all.filter((row) => !visible.includes(row)).reduce((sum, row) => sum + (row.stats.tokens ?? 0), 0);

function Mini({ parts, whole = parts.reduce((sum, [, value]) => sum + value, 0) }: {
  parts: [string, number][];
  whole?: number;
}) {
  return (
    <span className="mini" aria-hidden="true">
      {parts.map(([color, value]) => (
        <i key={color} style={{ "--c": color, width: `${100 * share(value, whole)}%` } as CSSProperties} />
      ))}
    </span>
  );
}

function ListMenu({ families, unfolded, onFold }: {
  /** The sessions that have subagents. */
  families: string[];
  unfolded: ReadonlySet<string>;
  onFold: (ids: string[], open: boolean) => void;
}) {
  const { updateView, view: { sessionOrder: order } } = useApp();
  const { open, root, setOpen } = usePopup("");
  const all = families.every((id) => unfolded.has(id));
  const act = (action: () => void) => () => {
    action();
    setOpen(false);
  };
  const [, title] = SESSION_COLUMNS.find(([key]) => key === order.column)!;
  return (
    <div className="list-menu" ref={root}>
      <button
        className="tool"
        aria-label="Sort sessions"
        aria-expanded={open}
        title={`Sorted by ${title}. Select the same column again to reverse the order.`}
        onClick={() => setOpen(!open)}
      >
        {title}<Icon name={order.ascending ? "arrow.up" : "arrow.down"} size={12} />
      </button>
      {open && (
        <div className="menu">
          <span className="hint">Sort by</span>
          {SESSION_COLUMNS.map(([key, name]) => (
            <button key={key} onClick={act(() => updateView({ sessionOrder: selectSessionColumn(order, key) }))}>
              {name}
              {key === order.column && <Icon name={order.ascending ? "arrow.up" : "arrow.down"} size={13} />}
            </button>
          ))}
          {families.length > 0 && (
            <>
              <hr />
              <button onClick={act(() => onFold(families, !all))}>{all ? "Hide subagents" : "Show subagents"}</button>
            </>
          )}
        </div>
      )}
    </div>
  );
}

function SessionItem({ row, family, selected, subagent, onSelect }: {
  row: SessionRow;
  family: Family;
  selected: boolean;
  subagent?: "last" | "between";
  onSelect: () => void;
}) {
  const { computers } = useApp();
  const { app, parent, stats: { tokens }, thread } = row;
  const owner = sessionOwner(row, computers);
  const root = !subagent;
  const { last } = root ? family.stats : row.stats;
  const whole = family.stats.tokens;
  const time = last === null ? "—" : isToday(last) ? clockTime(last, false) : shortDay(new Date(last));
  const help = root
    ? family.subagents.length ? splitHelp(family) : `${number(tokens)} tokens`
    : `${number(tokens)} tokens · ${percent(share(tokens, whole), 1)} of the session`;
  return (
    <button
      className={subagent ? "session-row sub" : "session-row"}
      aria-pressed={selected}
      title={sessionHelp(row, subagent !== undefined)}
      onClick={onSelect}
    >
      {subagent ? (
        <i className={subagent === "last" ? "branch" : "branch continue"} />
      ) : (
        <AgentLogo app={app} size={24} />
      )}
      <span className="session-name">
        <span className="line">
          {parent && root && <Icon name="arrow.turn.down.right" size={11} className="secondary" />}
          <b className="cut">{root ? sessionName(row) : subagentName(row)}</b>
          {/* Sessions of one project share a name. The end of the ID tells them apart. */}
          {root && <code>{thread.slice(-4)}</code>}
          <span className="spacer" />
          {subagent ? (
            row.state !== "Quiet" && <Mark tint={stateTint(row)}>{sessionStatus(row)}</Mark>
          ) : row.state === "Quiet" ? (
            <Mark tint={stateTint(row)}>{sessionStatus(row)}</Mark>
          ) : (
            <Tag tint={stateTint(row)}>{sessionStatus(row)}</Tag>
          )}
        </span>
        <span className="line hint">
          <span className="cut">{root ? [owner, sessionModel(row)].filter(Boolean).join(" · ") : sessionModel(row)}</span>
          <span className="spacer" />
          <span className="line figure" title={`Last call ${stamp(last)} · ${help}`}>
            {time}
            {root
              ? family.subagents.length > 0 && <Mini parts={[["var(--main)", tokens ?? 0], ["var(--sub)", (whole ?? 0) - (tokens ?? 0)]]} />
              : <Mini parts={[["var(--sub)", Math.max(share(tokens, whole), 0.03)]]} whole={1} />}
            <span className="amount">{compact(root ? whole : tokens, 4)}</span>
          </span>
        </span>
      </span>
    </button>
  );
}

function Fold({ family, shown, open, onClick }: {
  family: Family;
  shown: number;
  open: boolean;
  onClick: () => void;
}) {
  const { root, subagents, stats } = family;
  const running = subagents.filter(({ state }) => state === "Working").length;
  const attention = subagents.filter(({ state }) => state === "Attention").length;
  const rest = (stats.tokens ?? 0) - (root.stats.tokens ?? 0);
  return (
    <button
      className="fold hint"
      aria-expanded={open}
      title={`${splitHelp(family)}\n${running} running · ${attention} needing attention · ${subagents.length - running - attention} idle`}
      onClick={onClick}
    >
      <i className={shown ? "branch continue" : "branch"} />
      <Icon name="chevron.right" size={11} />
      <i className="dot sub" />
      {countLabel(subagents.length, "subagent")}
      <span className="spacer" />
      {!open && attention > 0 && <Mark tint="var(--gold)">{`${attention} ${attention === 1 ? "needs" : "need"} attention`}</Mark>}
      {!open && !attention && running > 0 && <Mark tint="var(--aqua)">{`${running} running`}</Mark>}
      <span className="amount">{compact(rest, 4)}</span>
      <span>{percent(share(rest, stats.tokens))}</span>
    </button>
  );
}
