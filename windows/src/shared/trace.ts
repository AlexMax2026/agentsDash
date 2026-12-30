import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { dispatch, traceJSON } from "./bridge";
import { indexed, inspectorOf, type Inspector } from "./detail";
import { isRunning } from "./sessions";
import { useApp, type ViewSelection } from "./state";
import type { ActivityEvent, DetailResponse, EventId, SessionRow, TraceRequest } from "./types";

interface Shown {
  /** Where the user went. Without one, the latest calls show and new ones follow. */
  place: TraceRequest | null;
  data: Inspector | null;
  selection: EventId | null;
  /** The whole turn shows in place of an event. */
  summary: boolean;
  expanded: ReadonlySet<EventId>;
  pinned: boolean;
  /** What to select at a new place. Until its calls are there, the old ones stay and the page keeps its height. */
  next?: { selection: EventId | null };
}
const START: Shown = { place: null, data: null, selection: null, summary: false, expanded: new Set(), pinned: false };

function arrived(last: Shown, data: Inspector, anchor: EventId | undefined, page: boolean): Shown {
  const { next, ...kept } = last;
  const { expanded, selection, summary } = next
    ? { expanded: new Set<EventId>(), selection: next.selection, summary: false }
    : last;
  const open = summary && last.data?.turn === data.turn;
  const found = data.event(selection) !== undefined;
  // The table of the page opens a call only when asked.
  if (found || open || page) return { ...kept, data, expanded, selection: found ? selection : null, summary: open };
  const first = data.event(anchor) ?? data.event(data.rows[0]) ?? data.terminal;
  return {
    ...kept,
    data,
    expanded: new Set(first && [data.root(first).id]),
    selection: first?.id ?? null,
    summary: first?.kind === "Turn",
  };
}

export type Trace = ReturnType<typeof useTrace>;

/**
 * The calls of a session, and where the user is in them. The sheet asks for new calls itself. The page asks when the
 * row of its list changes.
 */
export function useTrace(
  origin: TraceRequest,
  live: boolean,
  listed?: { row: SessionRow; /** Changes with each answer of the list. */ read: unknown },
) {
  const { revision, updateView, view: { detailTab, interval }, windowFocused, windowVisible } = useApp();
  const [shown, setShown] = useState(START);
  const [issue, setIssue] = useState<string | null>(null);
  const { data, expanded, pinned, place, selection, summary } = shown;
  const raw = detailTab === "Raw events";
  const query: TraceRequest = { ...(place ?? origin), raw };
  const follows = live && !query.offset && query.anchor == null && !query.turn;
  const following = live && (listed ? isRunning(listed.row) : data?.running === true);
  // Reading stops in the background, but never before the first answer.
  const idle = (pinned && following) || (follows && !(windowFocused && windowVisible) && data !== null);
  // A refresh moves the edges of the list. That alone changes nothing, since the row has the numbers of the range.
  const { start: _start, end: _end, ...unscoped } = query;
  const question = JSON.stringify([listed && !place ? unscoped : query, listed?.row, revision]);
  // The raw view also shows lines that are no events, and agy rewrites a step while it runs. The row tells neither.
  const unseen =
    listed !== undefined &&
    follows &&
    !place &&
    ((raw && query.app === "Codex") || (query.app === "agy" && ["Working", "Attention"].includes(listed.row.state)));

  const latest = useRef({ query, page: false, due: false });
  useLayoutEffect(() => {
    latest.current = { query, page: listed !== undefined, due: !idle && (issue !== null || unseen) };
  });
  const state = useRef({ turn: 0, reading: false });
  const read = useCallback(async () => {
    const turn = ++state.current.turn;
    state.current.reading = true;
    const { page, query: asked } = latest.current;
    try {
      const detail = await dispatch<DetailResponse>(["detail", traceJSON(asked)]);
      const answer = inspectorOf(detail);
      if (turn !== state.current.turn) return;
      setShown((last) => arrived(last, answer, asked.anchor, page));
      setIssue(null);
    } catch (error) {
      if (turn !== state.current.turn) return;
      setIssue(error instanceof Error ? error.message : String(error));
    }
    state.current.reading = false;
  }, []);

  useEffect(() => {
    if (idle) return;
    void read();
    return () => {
      state.current = { turn: state.current.turn + 1, reading: false };
    };
  }, [idle, question, read]);
  useEffect(() => {
    if (latest.current.due && !state.current.reading) void read();
  }, [listed?.read, read]);
  const polls = !listed && follows && !idle;
  useEffect(() => {
    if (!polls) return;
    const timer = setInterval(() => {
      if (!state.current.reading) void read();
    }, Math.max(1, interval) * 1000);
    return () => clearInterval(timer);
  }, [interval, polls, read]);
  useEffect(() => {
    if (!following) setShown((last) => (last.pinned ? { ...last, pinned: false } : last));
  }, [following]);

  const change = (patch: Partial<Shown>) => setShown((last) => ({ ...last, ...patch }));
  const go = (to: TraceRequest | null, selected: EventId | null = null) =>
    change({ place: to, pinned: false, next: { selection: selected } });
  const control =
    following && (follows || pinned)
      ? {
          name: pinned ? "Resume" : "Pause",
          help: pinned ? "Follow new calls again" : "Pause automatic scrolling to new calls",
          act: () => change({ pinned: !pinned }),
        }
      : following && place
        ? { name: "Latest", help: "Go to the latest calls", act: () => go(null) }
        : null;

  return {
    data,
    issue,
    raw,
    expanded,
    summary,
    event: summary ? undefined : data?.event(selection),
    scoped: Boolean(query.start || query.end || query.window || query.content || query.direction),
    /** Null when the session gets no new calls. */
    control,
    /** Shows an event, or the whole turn without one. */
    pick(event: ActivityEvent | null) {
      const patch: Partial<Shown> = { selection: event?.id ?? null, summary: !event || event.kind === "Turn" };
      if (event && data) {
        patch.expanded = new Set(expanded).add(data.root(event).id);
        // It is on another page of the raw view.
        if (raw && !data.rows.includes(event.id)) {
          patch.place = { ...query, anchor: event.id };
          patch.pinned = false;
        }
      }
      change(patch);
    },
    close: () => change({ selection: null, summary: false }),
    toggle(id: EventId) {
      const next = new Set(expanded);
      if (!next.delete(id)) next.add(id);
      change({ expanded: next });
    },
    /** The selected event stays in the other view. */
    setTab(tab: ViewSelection["detailTab"]) {
      if (tab === detailTab) return;
      const id = summary ? data?.terminal?.id : selection;
      const at = id != null && !indexed(id) ? { turn: data?.turn, anchor: undefined } : { anchor: id ?? undefined };
      updateView({ detailTab: tab });
      change({ place: { ...query, ...at, offset: 0 }, pinned: false });
    },
    turnTo: (anchor: EventId) => go({ ...query, anchor, turn: undefined, offset: 0 }),
    pageTo: (offset: number) => go({ ...query, anchor: undefined, turn: data?.turn, offset }),
    showAll() {
      const anchor = selection !== null && indexed(selection) ? selection : data?.terminal?.id;
      go({ app: origin.app, thread: origin.thread, computer: origin.computer, anchor }, listed ? selection : null);
    },
  };
}
