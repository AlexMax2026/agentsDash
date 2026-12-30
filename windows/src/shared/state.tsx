import { boundRange, fullUsage, useTimeline } from "./timeline";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  cancelExport as bridgeCancelExport,
  dispatch,
  exportRequests as bridgeExportRequests,
  getAutostart,
  getHostState,
  hostSend,
  listenEvent,
  pickExportDestination,
  setAutostart,
  quitApp,
  setWindowTheme,
} from "./bridge";
import { isCalibrating, useCalibration } from "./calibration";
import { historyRangeStart, midnight } from "./format";
import { monitorFields, type MonitorOrder } from "./monitorOrder";
import type { ModelOrder } from "./models";
import { subscribeRules } from "./rules";
import { HERE } from "./computers";
import { STATE_FILTERS, type StateFilter } from "./sessions";
import type {
  Calibration,
  CollectorStatus,
  Computer,
  Coverage,
  HistoryRangeKey,
  HostState,
  OptionRow,
  PageFilterState,
  PageId,
  Point,
  Pricing,
  Scope,
  ScopePayload,
  Source,
  TokenRates,
  TraceRequest,
} from "./types";

type FooterInfo = {
  /** Replaces every older word about the computers. */
  scope?: Scope;
  /** One text, or several from the longest to the shortest. */
  summary?: string | string[];
  lost?: number | null;
  issue?: string;
  updated?: number | null;
};

export const NOTHING_READ: FooterInfo = { updated: null, summary: "", lost: null };

export interface OverviewSelection {
  range: "24h" | "7d" | "30d";
  grouping: "Model" | "App";
  metric: "Tokens" | "Cost" | "Request I/O" | "Data I/O";
  sort: "Status" | "Recent" | "Cost" | "Tokens" | "Time";
  ascending: boolean;
  /** Null lists every session. */
  state: "Attention" | "Ready for input" | "Working" | null;
}

/** How many days before today the gateway requests of each period begin. */
export const NETWORK_PERIODS = { Today: 0, "7 days": 6, Retained: null };

/** How many seconds may lie between two reads of a page that follows the logs. */
export const INTERVALS = [1, 2, 3, 5, 10];

export interface HistoryOrder {
  column: "name" | ViewSelection["historyMetric"];
  ascending: boolean;
}

export interface ViewSelection {
  page: PageId;
  settingsSection: "general" | "sources" | "computers" | "data";
  theme: "Dark" | "Light";
  interval: number;
  eventFields: "Summary" | "JSON";
  pageFilters: Partial<Record<PageId, PageFilterState>>;
  overview: OverviewSelection;
  monitorMinutes: number;
  monitorOrder: MonitorOrder;
  usageMinutes: number;
  monitorUnit: "tokens" | "cost";
  usageUnit: "tokens" | "cost";
  sessionState: StateFilter;
  sessionOrder: { column: string; ascending: boolean };
  sessionId: string | null;
  sessionChart: { logarithmic: boolean };
  detailTab: "Call tree" | "Raw events";
  modelRange: HistoryRangeKey;
  modelOrder: ModelOrder;
  /** The oldest choice comes first. One shows its details, and several are compared. */
  modelPicked: string[];
  modelUnitemized: boolean;
  resourceTab: "Processes" | "Storage" | "Ports" | "Automation";
  networkTab: "Gateway traffic" | "Process sockets";
  networkPeriod: keyof typeof NETWORK_PERIODS;
  historySource: "Activity" | "Gateway";
  historyMetric: "Bytes" | "Tokens" | "Active time" | "Sessions" | "Models used";
  historyGroup: "App" | "Model";
  historyPeriod: "Daily" | "Weekly" | "Cumulative";
  historyRange: HistoryRangeKey;
  historySegment: "Total" | "Sent" | "Received";
  historyExplored: boolean;
  /** What the breakdown below the calendar covers. A week or a day is the one that was picked. */
  historyScope: "Full range" | "Last 7 days" | "Last 24h" | "Week" | "Day";
  /** Null sorts the breakdown by the metric of the calendar. */
  historyOrder: HistoryOrder | null;
  /** Null follows today. */
  selectedDayMs: number | null;
  calibrated: boolean;
}

const DEFAULT_FILTERS: PageFilterState = {
  minutes: 60,
  app: "",
  project: "",
  model: "",
  window: "",
  content: "",
  direction: "",
  computer: "",
};

const DEFAULT_VIEW: ViewSelection = {
  page: "overview",
  settingsSection: "general",
  theme: "Dark",
  interval: 3,
  eventFields: "Summary",
  pageFilters: {},
  overview: {
    range: "7d",
    grouping: "Model",
    metric: "Tokens",
    sort: "Status",
    ascending: false,
    state: null,
  },
  monitorMinutes: 240,
  monitorOrder: { field: "status", ascending: false },
  usageMinutes: fullUsage,
  monitorUnit: "tokens",
  usageUnit: "tokens",
  sessionState: "",
  sessionOrder: { column: "lastCall", ascending: false },
  sessionId: null,
  sessionChart: { logarithmic: false },
  detailTab: "Call tree",
  modelRange: "30d",
  modelOrder: { column: "Tokens", ascending: false },
  modelPicked: [],
  modelUnitemized: false,
  resourceTab: "Processes",
  networkTab: "Gateway traffic",
  networkPeriod: "Today",
  historySource: "Activity",
  historyMetric: "Bytes",
  historyGroup: "App",
  historyPeriod: "Daily",
  historyRange: "1yr",
  historySegment: "Total",
  historyExplored: false,
  historyScope: "Full range",
  historyOrder: null,
  selectedDayMs: null,
  calibrated: false,
};

const withComputer = ({ pageFilters }: ViewSelection, from: PageId, to: PageId): ViewSelection["pageFilters"] => ({
  ...pageFilters,
  [to]: { ...DEFAULT_FILTERS, ...pageFilters[to], computer: pageFilters[from]?.computer ?? "" },
});

const STORAGE_KEY = "agentsdash.windows.view.v1";

function loadView(): ViewSelection {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_VIEW;
    const parsed = JSON.parse(raw) as Partial<ViewSelection>;
    return {
      ...DEFAULT_VIEW,
      ...parsed,
      interval: INTERVALS.includes(parsed.interval!) ? parsed.interval! : DEFAULT_VIEW.interval,
      monitorMinutes: Number.isInteger(parsed.monitorMinutes) ? boundRange("monitor", parsed.monitorMinutes!) : DEFAULT_VIEW.monitorMinutes,
      monitorOrder: parsed.monitorOrder && monitorFields.includes(parsed.monitorOrder.field) && typeof parsed.monitorOrder.ascending === "boolean"
        ? parsed.monitorOrder : DEFAULT_VIEW.monitorOrder,
      usageMinutes: Number.isInteger(parsed.usageMinutes) ? boundRange("usage", parsed.usageMinutes!) : fullUsage,
      networkPeriod: parsed.networkPeriod! in NETWORK_PERIODS ? parsed.networkPeriod! : DEFAULT_VIEW.networkPeriod,
      overview: { ...DEFAULT_VIEW.overview, ...(parsed.overview ?? {}) },
      sessionState: STATE_FILTERS.includes(parsed.sessionState!) ? parsed.sessionState! : DEFAULT_VIEW.sessionState,
      sessionOrder: { ...DEFAULT_VIEW.sessionOrder, ...(parsed.sessionOrder ?? {}) },
      sessionChart: { logarithmic: parsed.sessionChart?.logarithmic === true },
    };
  } catch {
    return DEFAULT_VIEW;
  }
}

export interface DrillDown {
  from: PageId;
  span: Point | null;
  chartRange: [number, number] | null;
  filters: PageFilterState;
  search: string;
}

/** What a quit would stop, in the order in which it is asked about. */
export type QuitQuestion = "export" | "gateway";

export interface GatewayFields {
  model: string;
  session: string;
}

export interface AppContextValue {
  timeline: ReturnType<typeof useTimeline>;
  view: ViewSelection;
  updateView: (patch: Partial<ViewSelection> | ((prev: ViewSelection) => ViewSelection)) => void;
  page: PageId;
  back: PageId | null;
  drillDown: DrillDown | null;
  filters: PageFilterState;
  search: string;
  setSearch: (term: string) => void;
  gatewayFields: GatewayFields;
  setGatewayFields: (fields: GatewayFields) => void;
  selectFilter: (key: keyof PageFilterState, value: string | number) => void;
  clearFilters: () => void;
  navigate: (target: PageId) => void;
  openModels: (name?: string) => void;
  openSessionsForModel: (model: string, edges: [number, number]) => void;
  openSessionsForSpan: (from: PageId, span: Point, chartRange?: [number, number] | null) => void;
  openSessionsForLane: (app: string, project: string, sessionId: string, minutes: number) => void;
  openHistoryDay: (dayMs: number) => void;
  openHistoryModel: (model: string) => void;
  showUnitemized: (sinceMs: number) => void;
  returnFromDrillDown: () => void;
  resetView: () => void;
  hostState: HostState | null;
  hostFatal: string | null;
  sources: Source[];
  collectorActive: boolean;
  /** The check of all history files that runs, and for a few seconds after its end how it went. */
  calibration: Calibration | null;
  calibrating: boolean;
  /** Goes to Settings, which shows the progress and the sources, and starts a check there. */
  openCalibration: () => void;
  hostAction: (op: string, data?: unknown) => Promise<boolean>;
  /** As the last reply told them. Empty while this one is alone. */
  computers: Computer[];
  keepComputers: (found?: Computer[]) => void;
  /** Reads all of them for Settings. A failure keeps the list. */
  loadComputers: () => Promise<void>;
  /** Asks for a page that can show one computer. A choice that is gone is cleared, and all of them answer. */
  readStatistics: <T extends Coverage>(command: "report" | "overview", scope: ScopePayload) => Promise<T>;
  /** Up to when the numbers on screen are complete. Null for an answer that does not say it. */
  scope: Scope | null;
  /** A one-time link from Overview. Account keys are not saved with the view. */
  usageFocus: string | null;
  setUsageFocus: (key: string | null) => void;
  catalog: OptionRow[];
  revision: number;
  resourceRefresh: number;
  refresh: () => void;
  paused: boolean;
  setPaused: (v: boolean) => void;
  windowFocused: boolean;
  windowVisible: boolean;
  autoRefresh: boolean;
  updatedAt: number | null;
  /** From the longest to the shortest text. */
  footerSummary: string[];
  lostEvents: number | null;
  /** Why the last refresh failed. The page still shows what it read before. */
  refreshIssue: string | null;
  reportFooter: (info: FooterInfo) => void;
  followPricing: (pricing: Pricing | null | undefined) => void;
  setModelPrice: (model: string, rates: TokenRates | null) => Promise<void>;
  trace: TraceRequest | null;
  setTrace: (trace: TraceRequest | null) => void;
  capturePanel: { open: boolean; tab: "Capture" | "Rules" | "Approvals" | "Storage" };
  openCapture: (tab?: "Capture" | "Rules" | "Approvals" | "Storage") => void;
  closeCapture: () => void;
  problem: string | null;
  setProblem: (msg: string | null) => void;
  quitQuestion: QuitQuestion | null;
  setQuitQuestion: (question: QuitQuestion | null) => void;
  /** Asks about each thing that it would stop, then quits. `agreed` is the last question with a yes. */
  quit: (agreed?: QuitQuestion) => Promise<void>;
  /** Without bytes it still looks for the requests. */
  exporting: { bytes: number } | null;
  startExport: (scopeJson: string) => Promise<void>;
  /** Returns once the unfinished file is gone. */
  cancelExport: () => Promise<void>;
  rulesTick: number;
}

const AppContext = createContext<AppContextValue | null>(null);

export function AppProvider({ children }: { children: ReactNode }) {
  const [view, setView] = useState<ViewSelection>(loadView);
  const [drillDown, setDrillDown] = useState<DrillDown | null>(null);
  const [searches, setSearches] = useState<Partial<Record<PageId, string>>>({});
  const [gatewayFields, setGatewayFields] = useState<GatewayFields>({ model: "", session: "" });
  const [hostState, setHostState] = useState<HostState | null>(null);
  const [hostFatal, setHostFatal] = useState<string | null>(null);
  const [sources, setSources] = useState<Source[]>([]);
  const [catalog, setCatalog] = useState<OptionRow[]>([]);
  const [revision, setRevision] = useState(1);
  const [resourceRefresh, setResourceRefresh] = useState(0);
  const [paused, setPaused] = useState(false);
  const [windowFocused, setWindowFocused] = useState(
    typeof document !== "undefined" ? document.hasFocus() : true,
  );
  const [windowVisible, setWindowVisible] = useState(
    typeof document !== "undefined" ? !document.hidden : true,
  );
  const [updatedAt, setUpdatedAt] = useState<number | null>(null);
  const [footerSummary, setFooterSummary] = useState<string[]>([]);
  const [refreshIssue, setRefreshIssue] = useState<string | null>(null);
  const [lostEvents, setLostEvents] = useState<number | null>(null);
  const [trace, setTrace] = useState<TraceRequest | null>(null);
  const [capturePanel, setCapturePanel] = useState<{
    open: boolean;
    tab: "Capture" | "Rules" | "Approvals" | "Storage";
  }>({ open: false, tab: "Capture" });
  const [problem, setProblem] = useState<string | null>(null);
  const [computers, setComputers] = useState<Computer[]>([]);
  const [scope, setScope] = useState<Scope | null>(null);
  const [usageFocus, setUsageFocus] = useState<string | null>(null);
  const [quitQuestion, setQuitQuestion] = useState<QuitQuestion | null>(null);
  const [exporting, setExporting] = useState<{ bytes: number } | null>(null);
  const [rulesTick, setRulesTick] = useState(0);

  const priceRefreshing = useRef(false);

  const page: PageId = drillDown ? "sessions" : view.page;
  const back: PageId | null = drillDown ? drillDown.from : null;

  const updateView = useCallback(
    (patch: Partial<ViewSelection> | ((prev: ViewSelection) => ViewSelection)) => {
      setView((prev) => {
        const next = typeof patch === "function" ? patch(prev) : { ...prev, ...patch };
        try {
          localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
        } catch {
        }
        return next;
      });
    },
    [],
  );

  const saveRange = useCallback((value: number) => {
    if (page === "monitor") updateView({ monitorMinutes: value });
    if (page === "usage") updateView({ usageMinutes: value });
  }, [page, updateView]);
  const timeline = useTimeline(page, page === "usage" ? view.usageMinutes : view.monitorMinutes, saveRange);

  const refresh = useCallback(() => {
    setRefreshIssue(null);
    setRevision((r) => r + 1);
  }, []);

  // A collector event changes the global revision, but only a user's refresh should rescan this PC.
  const refreshPage = useCallback(() => {
    if (page === "resources") setResourceRefresh(value => value + 1);
    else refresh();
  }, [page, refresh]);

  const exportTask = useRef<Promise<void> | null>(null);
  const startExport = useCallback((scopeJson: string) => {
    const run = async () => {
      try {
        const dest = await pickExportDestination("agentsDash-requests.json");
        if (!dest) return;
        setExporting({ bytes: 0 });
        await bridgeExportRequests(scopeJson, dest);
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        if (!message.includes("cancelled")) setProblem(message);
      } finally {
        exportTask.current = null;
        setExporting(null);
      }
    };
    return (exportTask.current ??= run());
  }, []);
  const cancelExport = useCallback(async () => {
    await bridgeCancelExport();
    await exportTask.current;
  }, []);

  const isExporting = exporting !== null;
  const isListening = hostState?.gateway?.state === "Listening";
  const quit = useCallback(
    async (agreed?: QuitQuestion) => {
      const question = isExporting && !agreed ? "export" : isListening && agreed !== "gateway" ? "gateway" : null;
      setQuitQuestion(question);
      if (question) return;
      if (isExporting) await cancelExport();
      await quitApp(false).catch(() => {});
    },
    [cancelExport, isExporting, isListening],
  );
  // The system tray can ask for it at any time.
  const latestQuit = useRef(quit);
  useLayoutEffect(() => {
    latestQuit.current = quit;
  });

  useEffect(() => {
    document.documentElement.dataset.theme = view.theme === "Light" ? "light" : "dark";
    setWindowTheme(view.theme).catch(() => {});
  }, [view.theme]);

  useEffect(() => subscribeRules(() => setRulesTick((t) => t + 1)), []);

  useEffect(() => {
    const onFocus = () => {
      setWindowFocused(true);
      setWindowVisible(true);
    };
    const onBlur = () => setWindowFocused(false);
    const onVis = () => setWindowVisible(!document.hidden);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, []);

  useEffect(() => {
    let active = true;
    const unlisteners: (() => void)[] = [];
    const track = (remove: () => void) => {
      if (active) unlisteners.push(remove);
      else remove();
    };
    listenEvent<boolean>("window-visible", setWindowVisible).then(track);

    getHostState().then(({ state, fatal }) => {
      if (!active) return;
      if (state) setHostState(state);
      if (fatal) setHostFatal(fatal);
    });

    listenEvent<HostState>("host-state", (st) => {
      if (active) setHostState(st);
    }).then(track);
    listenEvent<string>("host-fatal", (msg) => {
      if (active) setHostFatal(msg);
    }).then(track);
    listenEvent<string>("navigate-action", (target) => {
      if (!active) return;
      if (target === "approvals") {
        setCapturePanel({ open: true, tab: "Approvals" });
      } else if (target === "monitor") {
        setDrillDown(null);
        updateView({ page: "monitor" });
        refresh();
      }
    }).then(track);
    listenEvent<void>("confirm-quit", () => {
      if (active) void latestQuit.current();
    }).then(track);
    listenEvent<number>("export-progress", (bytes) => {
      if (active) setExporting((prev) => prev && { bytes });
    }).then(track);

    return () => {
      active = false;
      unlisteners.forEach((u) => u());
    };
  }, [refresh, updateView]);

  const previousHost = useRef<HostState | null>(null);
  useEffect(() => {
    const old = previousHost.current;
    previousHost.current = hostState;
    if (!old || !hostState) return;
    const cal = hostState.calibration;
    const ended = (cal.phase === "complete" || cal.phase === "interrupted") &&
      (old.calibration.stamp !== cal.stamp || old.calibration.phase !== cal.phase);
    if (!paused && windowVisible && (ended || old.compared?.time !== hostState.compared?.time ||
        old.collection.state !== hostState.collection.state || old.attention !== hostState.attention)) {
      refresh();
    }
  }, [hostState, paused, windowVisible, refresh]);

  useEffect(() => {
    let cancelled = false;
    dispatch<CollectorStatus>(["collector-status", "--sources"])
      .then((res) => {
        if (!cancelled && res?.sources) setSources(res.sources);
      })
      .catch(() => {});
    dispatch<OptionRow[]>(["catalog"])
      .then((rows) => {
        if (!cancelled && Array.isArray(rows)) setCatalog(rows);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [revision, page]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "r") {
        e.preventDefault();
        refreshPage();
      } else if ((e.ctrlKey || e.metaKey) && e.key === ",") {
        e.preventDefault();
        setDrillDown(null);
        updateView({ page: "settings" });
        refresh();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "q") {
        e.preventDefault();
        void quit();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [quit, refresh, refreshPage, updateView]);

  const filters: PageFilterState = useMemo(() => {
    if (drillDown) return drillDown.filters;
    return { ...DEFAULT_FILTERS, ...(view.pageFilters[page] ?? {}) };
  }, [drillDown, page, view.pageFilters]);

  const search = drillDown ? drillDown.search : (searches[page] ?? "");

  const setSearch = useCallback(
    (term: string) => {
      if (drillDown) {
        setDrillDown((d) => (d ? { ...d, search: term } : d));
      } else {
        setSearches((prev) => ({ ...prev, [page]: term }));
      }
    },
    [drillDown, page],
  );

  const selectFilter = useCallback(
    (key: keyof PageFilterState, value: string | number) => {
      const apply = (cur: PageFilterState): PageFilterState => {
        const next = { ...cur, [key]: value };
        if (key === "app" && cur.app !== value) {
          next.project = "";
          next.model = "";
          next.window = "";
        } else if (key === "project" && cur.project !== value) {
          next.model = "";
          next.window = "";
        }
        return next;
      };
      if (drillDown) {
        setDrillDown((d) => (d ? { ...d, filters: apply(d.filters) } : d));
      } else {
        updateView((prev) => ({
          ...prev,
          pageFilters: {
            ...prev.pageFilters,
            [page]: apply({ ...DEFAULT_FILTERS, ...(prev.pageFilters[page] ?? {}) }),
          },
        }));
      }
    },
    [drillDown, page, updateView],
  );

  const clearFilters = useCallback(() => {
    if (page === "network") {
      setGatewayFields({ model: "", session: "" });
    }
    if (drillDown) {
      setDrillDown((d) =>
        d ? { ...d, filters: { ...DEFAULT_FILTERS, minutes: d.filters.minutes, computer: d.filters.computer } } : d,
      );
    } else {
      updateView((prev) => {
        const current = { ...DEFAULT_FILTERS, ...prev.pageFilters[page] };
        return {
          ...prev,
          pageFilters: {
            ...prev.pageFilters,
            [page]: { ...DEFAULT_FILTERS, minutes: current.minutes, computer: current.computer },
          },
        };
      });
    }
  }, [drillDown, page, updateView]);

  const keepComputers = useCallback((found: Computer[] = []) => {
    setComputers((known) => (JSON.stringify(known) === JSON.stringify(found) ? known : found));
  }, []);
  const loadComputers = useCallback(async () => {
    keepComputers((await dispatch<{ computers: Computer[] }>(["computers"])).computers);
  }, [keepComputers]);
  const latestChoice = useRef({ computer: filters.computer, selectFilter });
  useLayoutEffect(() => {
    latestChoice.current = { computer: filters.computer, selectFilter };
  });
  const readStatistics = useCallback(
    async <T extends Coverage>(command: "report" | "overview", scope: ScopePayload): Promise<T> => {
      const answer = await dispatch<T>([command, JSON.stringify(scope)]);
      keepComputers(answer.computers);
      const { computer } = scope;
      const unknown = answer.scope ? answer.scope.unknown : !answer.computers?.some(({ id }) => id === computer);
      if (!computer || computer === HERE || !unknown) return answer;
      // Another choice by now has its own read.
      const { computer: chosen, selectFilter } = latestChoice.current;
      if (chosen === computer) selectFilter("computer", "");
      return dispatch<T>([command, JSON.stringify({ ...scope, computer: "" })]);
    },
    [keepComputers],
  );

  const navigate = useCallback(
    (target: PageId) => {
      setDrillDown(null);
      updateView({ page: target });
      refresh();
    },
    [refresh, updateView],
  );

  const openModels = useCallback(
    (name?: string) => {
      setDrillDown(null);
      updateView((prev) => ({
        ...prev,
        page: "model",
        modelRange: prev.overview.range,
        modelUnitemized: false,
        modelPicked: name ? [name] : prev.modelPicked,
        pageFilters: withComputer(prev, "overview", "model"),
      }));
      refresh();
    },
    [refresh, updateView],
  );

  const openSessionsForSpan = useCallback(
    (from: PageId, span: Point, chartRange: [number, number] | null = null) => {
      const base = { ...DEFAULT_FILTERS, ...(view.pageFilters[from] ?? {}) };
      setDrillDown({ from, span, chartRange, filters: base, search: "" });
      refresh();
    },
    [refresh, view.pageFilters],
  );

  const openSessionsForModel = useCallback(
    (model: string, edges: [number, number]) => {
      const base = { ...DEFAULT_FILTERS, ...(view.pageFilters.model ?? {}), model };
      const span: Point = {
        start: edges[0],
        end: edges[1],
        stats: {
          events: 0,
          threads: 0,
          models: 0,
          minutes: 0,
          sent: 0,
          received: 0,
          responses: 0,
          missing: 0,
          tools: 0,
          mix: [0, 0, 0, 0, 0, 0, 0, 0],
          bytes: 0,
          input: 0,
          output: 0,
          cached: 0,
          written: 0,
          tokens: 0,
          first: null,
          last: null,
          ttft: null,
          speed: null,
        },
        apps: [],
        models: [],
      };
      setDrillDown({ from: "model", span, chartRange: edges, filters: base, search: "" });
      refresh();
    },
    [refresh, view.pageFilters.model],
  );

  const openSessionsForLane = useCallback(
    (app: string, project: string, sessionId: string, minutes: number) => {
      updateView({ sessionId });
      setDrillDown({
        from: "monitor",
        span: null,
        chartRange: null,
        filters: { ...DEFAULT_FILTERS, app, project, minutes },
        search: "",
      });
      refresh();
    },
    [refresh, updateView],
  );

  const openHistoryDay = useCallback(
    (dayMs: number) => {
      setDrillDown(null);
      updateView((prev) => {
        const day = midnight(new Date(dayMs));
        const today = midnight(new Date());
        const start = historyRangeStart(prev.historyRange, today);
        const nextRange = day < start || day > today ? "1yr" : prev.historyRange;
        return {
          ...prev,
          page: "history",
          historySource: "Activity",
          historyRange: nextRange,
          selectedDayMs: day.getTime(),
          historyScope: "Day",
          historyExplored: true,
          pageFilters: withComputer(prev, "overview", "history"),
        };
      });
      refresh();
    },
    [refresh, updateView],
  );

  const openHistoryModel = useCallback(
    (model: string) => {
      setDrillDown(null);
      updateView((prev) => {
        const cal: HistoryRangeKey[] = ["3mo", "6mo", "1yr", "2yr", "5yr"];
        const nextRange: HistoryRangeKey = cal.includes(prev.modelRange) ? prev.modelRange : "3mo";
        const { app, computer, project } = { ...DEFAULT_FILTERS, ...prev.pageFilters.model };
        return {
          ...prev,
          page: "history",
          historySource: "Activity",
          historyRange: nextRange,
          historyExplored: false,
          historyScope: "Full range",
          selectedDayMs: null,
          pageFilters: {
            ...prev.pageFilters,
            history: { ...DEFAULT_FILTERS, app, computer, project, model },
          },
        };
      });
      refresh();
    },
    [refresh, updateView],
  );

  const showUnitemized = useCallback(
    (sinceMs: number) => {
      setDrillDown(null);
      const today = midnight(new Date());
      const order: HistoryRangeKey[] = ["7d", "30d", "3mo", "6mo", "1yr", "2yr", "5yr"];
      const picked =
        order.find((r) => historyRangeStart(r, today).getTime() <= sinceMs) ?? "5yr";
      setSearches((s) => ({ ...s, model: "" }));
      updateView((prev) => ({
        ...prev,
        page: "model",
        modelRange: picked,
        modelUnitemized: true,
        modelPicked: [],
        pageFilters: { ...prev.pageFilters, model: { ...DEFAULT_FILTERS } },
      }));
      refresh();
    },
    [refresh, updateView],
  );

  const returnFromDrillDown = useCallback(() => {
    if (!drillDown) return;
    const target = drillDown.from;
    setDrillDown(null);
    updateView({ page: target });
    refresh();
  }, [drillDown, refresh, updateView]);

  const resetView = useCallback(() => {
    setDrillDown(null);
    setSearches({});
    setGatewayFields({ model: "", session: "" });
    // The settings of the app are no view choices.
    updateView(({ calibrated, eventFields, interval, theme }) => ({
      ...DEFAULT_VIEW,
      calibrated,
      eventFields,
      interval,
      theme,
    }));
    refresh();
  }, [refresh, updateView]);

  const hostAction = useCallback(
    async (op: string, data?: unknown) => {
      try {
        await hostSend(op, data ?? {});
        if (op === "calibrate") updateView({ calibrated: true });
        // These change what the pages read.
        if (["done", "undone", "answer"].includes(op)) refresh();
        return true;
      } catch (error) {
        setProblem(error instanceof Error ? error.message : String(error));
        return false;
      }
    },
    [refresh, updateView],
  );

  const calibration = useCalibration(hostState?.calibration);
  const calibrating = calibration !== null && isCalibrating(calibration);
  const openCalibration = useCallback(() => {
    navigate("settings");
    updateView({ settingsSection: "sources" });
  }, [navigate, updateView]);

  const followPricing = useCallback(
    (pricing: Pricing | null | undefined) => {
      if (!pricing?.stale?.length || paused || priceRefreshing.current) return;
      priceRefreshing.current = true;
      dispatch<{ changed: boolean }>(["prices-refresh", JSON.stringify(pricing.stale)])
        .then((res) => {
          if (res?.changed) refresh();
        })
        .catch(() => {})
        .finally(() => {
          priceRefreshing.current = false;
        });
    },
    [paused, refresh],
  );

  const setModelPrice = useCallback(
    async (model: string, rates: TokenRates | null) => {
      try {
        await dispatch(["set-price", JSON.stringify({ model, rates })]);
        refresh();
      } catch (error) {
        setProblem(error instanceof Error ? error.message : String(error));
      }
    },
    [refresh],
  );

  const reportFooter = useCallback(
    (info: FooterInfo) => {
      if (info.updated !== undefined) {
        setUpdatedAt(info.updated);
        setScope(info.scope ?? null);
      }
      if (info.updated !== undefined || info.issue !== undefined) setRefreshIssue(info.issue ?? null);
      if (info.summary !== undefined) setFooterSummary([info.summary].flat());
      if (info.lost !== undefined) setLostEvents(info.lost);
    },
    [],
  );
  // Another page tells when it was read itself.
  useEffect(() => reportFooter(NOTHING_READ), [page, reportFooter]);

  const openCapture = useCallback(
    (tab: "Capture" | "Rules" | "Approvals" | "Storage" = "Capture") => {
      setCapturePanel({ open: true, tab });
    },
    [],
  );

  const closeCapture = useCallback(() => {
    setCapturePanel((p) => ({ ...p, open: false }));
  }, []);

  const collectorActive =
    hostState?.collection.state === "running" || hostState?.collection.state === "delayed";

  const value = useMemo<AppContextValue>(
    () => ({
      view,
      updateView,
      timeline,
      page,
      back,
      drillDown,
      filters,
      search,
      setSearch,
      gatewayFields,
      setGatewayFields,
      selectFilter,
      clearFilters,
      navigate,
      openModels,
      openSessionsForModel,
      openSessionsForSpan,
      openSessionsForLane,
      openHistoryDay,
      openHistoryModel,
      showUnitemized,
      returnFromDrillDown,
      resetView,
      hostState,
      hostFatal,
      sources,
      collectorActive,
      calibration,
      calibrating,
      openCalibration,
      hostAction,
      computers,
      keepComputers,
      loadComputers,
      readStatistics,
      scope,
      usageFocus,
      setUsageFocus,
      catalog,
      revision,
      resourceRefresh,
      refresh: refreshPage,
      paused,
      setPaused,
      windowFocused,
      windowVisible,
      // Overview and Monitor stay live on a second display while another app has focus.
      autoRefresh: windowVisible && !paused && (windowFocused || page === "overview" || page === "monitor"),
      updatedAt,
      footerSummary,
      refreshIssue,
      lostEvents,
      reportFooter,
      followPricing,
      setModelPrice,
      trace,
      setTrace,
      capturePanel,
      openCapture,
      closeCapture,
      problem,
      setProblem,
      quitQuestion,
      setQuitQuestion,
      quit,
      exporting,
      startExport,
      cancelExport,
      rulesTick,
    }),
    [
      view,
      updateView,
      timeline,
      page,
      back,
      drillDown,
      filters,
      search,
      setSearch,
      gatewayFields,
      selectFilter,
      clearFilters,
      navigate,
      openModels,
      openSessionsForModel,
      openSessionsForSpan,
      openSessionsForLane,
      openHistoryDay,
      openHistoryModel,
      showUnitemized,
      returnFromDrillDown,
      resetView,
      hostState,
      hostFatal,
      sources,
      collectorActive,
      calibration,
      calibrating,
      openCalibration,
      hostAction,
      computers,
      keepComputers,
      loadComputers,
      readStatistics,
      scope,
      usageFocus,
      catalog,
      revision,
      resourceRefresh,
      refreshPage,
      paused,
      windowFocused,
      windowVisible,
      updatedAt,
      footerSummary,
      refreshIssue,
      lostEvents,
      reportFooter,
      followPricing,
      setModelPrice,
      trace,
      capturePanel,
      openCapture,
      closeCapture,
      problem,
      quitQuestion,
      quit,
      exporting,
      startExport,
      cancelExport,
      rulesTick,
    ],
  );

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

export function useApp(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) throw new Error("useApp must be used inside AppProvider");
  return ctx;
}

// Settings can stay mounted behind Capture. Re-read the actual registration when either the
// panel or Windows Settings gives focus back, including when a write was still in flight.
let changingStartup: Promise<void> | undefined;

export function useAutostart(fail: (message: string) => void) {
  const { windowFocused, windowVisible, capturePanel } = useApp();
  const [on, setOn] = useState(false);
  const [busy, setBusy] = useState(true);
  const [version, setVersion] = useState(0);
  useEffect(() => {
    if (!windowFocused || !windowVisible) return;
    let current = true;
    setBusy(true);
    void Promise.resolve(changingStartup).then(getAutostart).then(
      (found) => { if (current) setOn(found); },
      (error) => { if (current) fail(String(error)); },
    ).finally(() => { if (current) setBusy(false); });
    return () => { current = false; };
  }, [capturePanel.open, fail, version, windowFocused, windowVisible]);
  function toggle() {
    if (busy || changingStartup) return;
    setBusy(true);
    changingStartup = setAutostart(!on).catch((error) => fail(String(error))).finally(() => {
      changingStartup = undefined;
      setVersion((value) => value + 1);
    });
  }
  return { on, busy, toggle };
}
