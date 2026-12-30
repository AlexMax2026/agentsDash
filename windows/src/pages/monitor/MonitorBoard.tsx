import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { Blank } from "../../shared/components/Blank";
import { useEscape } from "../../shared/escape";
import { clockTime, stamp } from "../../shared/format";
import { Icon, type IconName } from "../../shared/icons";
import { usePopup } from "../../shared/popup";
import { needsLabel } from "../../shared/rules";
import { useApp } from "../../shared/state";
import type { LiveLane, LiveReport, LiveTimeData } from "../../shared/types";
import { clockOf, knownFor, ticksOf, timeAxis, type BoardLayout, type TimeAxis } from "./axis";
import { BoardCursor } from "./BoardCursor";
import { BoardPanel } from "./BoardPanel";
import { LaneDetail } from "./LaneDetail";
import { LaneRow } from "./LaneRow";
import { MonitorColumn } from "../../shared/components/MonitorSort";
import { ranked, ranking } from "./order";
import { markOf } from "./ownClock";
import { Patterns } from "./LaneTrack";
import { minutesOf, periodOf } from "./live";
import { Lights, TrackLegend } from "./TrackLegend";
import type { LiveUsage } from "./usage";
import { boardOf, GROUPS, keeping, laneId, laneName, matching, orderOf, visibleLane, type Order, type TrackKey } from "./words";

const STRIP = 40;

export function MonitorBoard({ report: source, time, usage, issue, layout, opened, setOpened }: {
  report: LiveReport;
  time: LiveTimeData;
  usage: LiveUsage;
  issue: string | null;
  layout: BoardLayout;
  opened: string | null;
  setOpened: (id: string | null) => void;
}) {
  const { hostAction, hostState, openSessionsForLane, paused, refresh, rulesTick, search, setSearch, timeline, view, windowVisible } = useApp();
  const at = useSeconds(windowVisible && !paused);
  const clock = clockOf(source, at, { paused, failing: issue !== null });
  const words = source.liveWords === true && hostState?.connection?.liveWords !== false;
  const report = useMemo(() => ({ ...source, lanes: source.lanes.map(lane => visibleLane(lane, words)) }), [source, words]);
  const multiple = (report.computers?.length ?? 0) > 1;
  // A range that could not be read leaves the axis as it was.
  const zooming = timeline.minutes !== view.monitorMinutes;
  const axis = timeAxis(clock, issue !== null && !zooming ? minutesOf(report) : timeline.minutes, layout.track);

  const [frame, setFrame] = useState<HTMLElement | null>(null);
  const attach = useCallback(
    (element: HTMLDivElement | null) => {
      timeline.attach(element);
      setFrame(element);
    },
    [timeline.attach],
  );
  // Only the marks of the tracks change, so nothing is drawn again.
  const light = useCallback(
    (key: TrackKey | null) => {
      if (key) frame!.dataset.lit = key;
      else delete frame!.dataset.lit;
    },
    [frame],
  );

  const sort = view.monitorOrder;
  const ids = useMemo(() => ranking(report.lanes, sort, usage.priced), [report.lanes, sort, usage.priced, rulesTick]);
  const held = useRef<{ order: Order; ids: string[] | null; sort: typeof sort; moved: number } | null>(null);
  // A pointer at rest must not hide that a session needs the user, so the hold ends after five seconds.
  const holding = () => held.current?.sort === sort && Date.now() - held.current.moved < 5000 ? held.current : null;
  const current = useMemo(() => boardOf(report.lanes), [report.lanes]);
  const frozen = holding();
  const board = keeping(current, frozen?.order ?? null);
  const term = search.trim();
  const shown = matching(board, term);
  const rows = ids && ranked(shown, frozen?.ids ?? ids);
  const inactive = rows?.quiet ?? shown.quiet;
  const quiet = inactive.filter(lane => !lane.stale);
  const [quietChoice, setQuietChoice] = useState<boolean | null>(null);
  const missed = board.needs.length - shown.needs.length;
  // A first start has nothing to look back on. The list says so.
  const warns = clock.seen > 0 && (clock.stale || (paused && issue !== null));

  useEscape(search !== "", () => setSearch(""));
  useEscape(opened !== null, () => setOpened(null));
  const menu = usePopup("monitor");
  const [spot, setSpot] = useState<{ lane: LiveLane; x: number; y: number } | null>(null);
  // The row leaves its group at once, even under the pointer.
  const mark = async ({ state, ...lane }: LiveLane, done: boolean) => {
    const id = laneId({ state, ...lane });
    await (done ? hostAction("done", { id, since: markOf({ state, ...lane }) }) : hostAction("undone", { id }));
    held.current = null;
  };
  const openSessions = (lane: LiveLane) =>
    openSessionsForLane(lane.app, lane.project, laneId(lane), view.monitorMinutes);
  const row = (lane: LiveLane) => {
    const id = laneId(lane);
    // The lines of a row come with the next report after a click on it.
    const open = opened === id && (lane.timeline?.detail != null || lane.origin?.here === false);
    const laneAxis = knownFor(lane, axis);
    return (
      <div key={id}>
        <LaneRow
          lane={lane}
          axis={laneAxis}
          layout={layout}
          usage={usage}
          sort={sort.field}
          open={open}
          onToggle={() => setOpened(opened === id ? null : id)}
          onDone={() => mark(lane, true)}
          onMenu={(event) => {
            event.preventDefault();
            const { left, top } = frame!.getBoundingClientRect();
            setSpot({ lane, x: event.clientX - left, y: event.clientY - top });
            menu.setOpen(true);
          }}
        />
        {open && <LaneDetail lane={lane} axis={laneAxis} onOpenSessions={() => openSessions(lane)} />}
      </div>
    );
  };

  const size = Object.fromEntries(
    (["gap", "name", "now", "context", "used", "head", "lane", "panel"] as const).map((key) => [`--${key}`, layout[key] + "px"]),
  );
  return (
    <Lights.Provider value={light}>
      <div
        className={clock.stale ? "board stale" : "board"}
        style={size as CSSProperties}
        ref={attach}
      >
        <Patterns />
        {warns && (
          <Strip
            icon="exclamationmark.triangle.fill"
            title={"Data stops at " + (clock.now - clock.seen < 12 * 3_600_000 ? clockTime(clock.seen) : stamp(clock.seen))}
            text="Agents may have moved on since. The rows show what was seen last."
            note={issue ?? "The collector reads what your agents write. Nothing new is read until it runs."}
          >
            {issue !== null ? (
              <button className="command" onClick={refresh}>Try again</button>
            ) : (
              hostState?.collection.state === "paused" && (
                <button className="command" onClick={() => hostAction("resume")}>Start collector</button>
              )
            )}
          </Strip>
        )}
        {missed > 0 && (
          <Strip icon={GROUPS.needs.icon} title={needsLabel(missed)} text="Hidden by the filter">
            <button className="command" onClick={() => setSearch("")}>Show all</button>
          </Strip>
        )}
        <div className="monitor-head cols">
          <MonitorColumn field="title" />
          <div className="timeline-axis" title="Pinch or drag horizontally to zoom the timeline, or hold Ctrl and scroll">
            <TrackLegend multiple={multiple} />
            <Ticks axis={axis} paused={paused} />
          </div>
          <MonitorColumn field="elapsed" />
          <MonitorColumn field="context" />
          <MonitorColumn field="usage" />
        </div>
        <div className="hairline" />
        <LaneList
          onHold={() => {
            const previous = holding();
            held.current = { order: previous?.order ?? orderOf(current), ids: previous?.ids ?? ids, sort, moved: Date.now() };
          }}
          onRelease={() => {
            held.current = null;
          }}
        >
          <div className="active-lanes">
            {rows ? rows.active.map(row) : (["needs", "yours", "working"] as const).map((group) => {
              const { icon, note, tint, title } = GROUPS[group];
              const lanes = shown[group];
              return (
                lanes.length > 0 && (
                  <section key={group}>
                    <div className="lane-group">
                      <span className="label" title={note}>
                        <span style={{ color: `var(--${clock.stale ? "secondary-ink" : tint})` }}>
                          <Icon name={icon} size={13} weight={1.5} />
                        </span>
                        <b>{title}</b>
                        <b className="secondary digits">{lanes.length}</b>
                      </span>
                    </div>
                    {lanes.map(row)}
                  </section>
                )
              );
            })}
            {inactive.filter(lane => lane.stale).map(row)}
          </div>
          {quiet.length > 0 && (
            <Quiet lanes={quiet} filtered={term !== ""} row={row} laneHeight={layout.lane}
              opened={opened} choice={quietChoice} onChange={setQuietChoice} />
          )}
          {!Object.values(shown).some((lanes) => lanes.length) &&
            (term ? (
              <Blank icon="magnifyingglass" title="No matching sessions" reason="Try another name, or clear the filter." />
            ) : clock.stale ? (
              <Blank
                icon="gauge"
                title={"Nothing was recorded " + periodOf(report)}
                reason="Start the collector to follow your agents."
              />
            ) : (
              <Blank
                icon="gauge"
                title={"No agent has run " + periodOf(report)}
                reason="New sessions show up here as soon as an agent starts."
              />
            ))}
        </LaneList>
        <div className="hairline" />
        <BoardPanel time={time} usage={usage} axis={axis} layout={layout} multiple={multiple} behind={report.behind} />
        <BoardCursor
          board={frame}
          report={report}
          time={time}
          usage={usage}
          axis={axis}
          layout={layout}
          top={(Number(warns) + Number(missed > 0)) * STRIP + layout.head}
        />
        {menu.open && spot && (
          <LaneMenu
            {...spot}
            root={menu.root}
            onClose={() => menu.setOpen(false)}
            onOpen={() => openSessions(spot.lane)}
            onMark={(done) => mark(spot.lane, done)}
          />
        )}
      </div>
    </Lights.Provider>
  );
}

function useSeconds(running: boolean): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!running) return;
    const tick = () => setNow(Date.now());
    tick();
    const timer = setInterval(tick, 1000);
    return () => clearInterval(timer);
  }, [running]);
  return now;
}

function Strip({ icon, title, text, note, children }: {
  icon: IconName;
  title: string;
  text: string;
  note?: string;
  children: ReactNode;
}) {
  return (
    <div className="strip" style={{ height: STRIP }} title={note}>
      <Icon name={icon} size={14} className="gold" />
      <b>{title}</b>
      <span className="cut secondary">{text}</span>
      <span className="spacer" />
      {children}
    </div>
  );
}

function Ticks({ axis, paused }: { axis: TimeAxis; paused: boolean }) {
  const { clock, minutes, width } = axis;
  const seen = axis.x(clock.seen);
  return (
    <div className="ticks digits">
      {ticksOf(axis).map(({ label, x }, i) => {
        // Leave room for a long start label and the clock at the right end.
        const crowded = i === 1 && width < 440 && minutes >= 600 && minutes % 60 !== 0;
        return !crowded && x < width - (paused ? 120 : 45) && <span key={i} style={{ left: x }}>{label}</span>;
      })}
      {clock.stale && seen > 60 && width - seen > 64 && <span className="gold" style={{ left: seen }}>last data</span>}
      {paused ? (
        <b className="gold">Paused {clockTime(clock.now)}</b>
      ) : (
        <b>
          {!clock.stale && <i className="dot" />}
          now
        </b>
      )}
    </div>
  );
}

function LaneList({ onHold, onRelease, children }: { onHold: () => void; onRelease: () => void; children: ReactNode }) {
  const list = useRef<HTMLDivElement>(null);
  const { view: { monitorOrder } } = useApp();
  useLayoutEffect(() => {
    list.current!.scrollTop = 0;
  }, [monitorOrder]);
  const [below, setBelow] = useState(0);
  const content = useRef<HTMLDivElement>(null);
  const count = useCallback(() => {
    const end = list.current!.getBoundingClientRect().bottom;
    const rows = [...list.current!.querySelectorAll(".lane")];
    setBelow(rows.filter((row) => row.getBoundingClientRect().top + 20 > end).length);
  }, []);
  useLayoutEffect(() => {
    // A disclosure can change the number below without resizing the viewport.
    const observer = new ResizeObserver(count);
    observer.observe(list.current!);
    observer.observe(content.current!);
    return () => observer.disconnect();
  }, [count]);
  const move = (event: KeyboardEvent) => {
    const rows = [...list.current!.querySelectorAll<HTMLElement>(".lane")];
    const target = event.target as HTMLElement;
    const at = rows.indexOf(target.closest<HTMLElement>(".lane")!);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = event.key === "ArrowDown" ? at + 1 : at < 0 ? rows.length - 1 : at - 1;
      rows[Math.min(rows.length - 1, Math.max(0, next))]?.focus();
    } else if (rows[at] === target && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      target.click();
    }
  };
  return (
    <div className="lanes-frame">
      <div
        className="lanes"
        ref={list}
        tabIndex={0}
        onScroll={count}
        onKeyDown={move}
        onPointerMove={onHold}
        onPointerLeave={onRelease}
      >
        <div ref={content}>{children}</div>
      </div>
      {below > 0 && <b className="below glass-panel digits">{below} more below</b>}
    </div>
  );
}

function Quiet({ lanes, filtered, row, laneHeight, opened, choice, onChange }: {
  lanes: LiveLane[]; filtered: boolean; row: (lane: LiveLane) => ReactNode; laneHeight: number;
  opened: string | null; choice: boolean | null; onChange: (open: boolean) => void;
}) {
  const header = useRef<HTMLButtonElement>(null);
  const [fits, setFits] = useState(false);
  const open = filtered || (choice ?? (fits || lanes.some(lane => laneId(lane) === opened)));
  useLayoutEffect(() => {
    if (choice !== null || filtered) return;
    const button = header.current!;
    const section = button.parentElement!;
    const list = section.closest<HTMLElement>(".lanes")!;
    // The list can stay the same size while a preceding session detail grows.
    const measure = () => {
      const end = button.getBoundingClientRect().bottom + list.scrollTop + lanes.length * laneHeight;
      setFits(end <= list.getBoundingClientRect().bottom);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(list);
    observer.observe(button);
    observer.observe(list.querySelector(".active-lanes")!);
    return () => observer.disconnect();
  }, [choice, filtered, lanes.length, laneHeight]);
  const { icon, note, title } = GROUPS.quiet;
  const names = lanes.slice(0, 3).map(laneName).join("  ·  ") + (lanes.length > 3 ? `  ·  ${lanes.length - 3} more` : "");
  return (
    <section>
      <button ref={header} className="quiet-row secondary" disabled={filtered} aria-expanded={open} onClick={() => onChange(!open)}>
        <span className="label" title={note}>
          <Icon name={icon} size={13} weight={1.5} />
          <b>{title}</b>
          <span className="digits">{lanes.length}</span>
        </span>
        <span className="cut">{!open && names}</span>
        {!filtered && (
          <span className="label">
            <Icon name={open ? "chevron.up" : "chevron.down"} size={11} />
            {open ? "Hide" : "Show"}
          </span>
        )}
      </button>
      {open && lanes.map(row)}
    </section>
  );
}

function LaneMenu({ lane: { state }, x, y, root, onClose, onOpen, onMark }: {
  lane: LiveLane;
  x: number;
  y: number;
  root: ReturnType<typeof usePopup>["root"];
  onClose: () => void;
  onOpen: () => void;
  onMark: (done: boolean) => void;
}) {
  const item = (title: string, run: () => void) => (
    <button
      onClick={() => {
        onClose();
        run();
      }}
    >
      {title}
    </button>
  );
  return (
    <div className="menu lane-menu" ref={root} style={{ left: `min(${x}px, 100% - 218px)`, top: `min(${y}px, 100% - 70px)` }}>
      {item("Open in Sessions", onOpen)}
      {state.marked && item(state.group === "quiet" ? "Move back from Quiet" : "Undo Done", () => onMark(false))}
      {(state.group === "needs" || state.group === "yours" || (state.group === "working" && state.phase === "limit")) &&
        item("Move to Quiet", () => onMark(true))}
    </div>
  );
}
