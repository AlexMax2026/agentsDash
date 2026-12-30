export type PageId =
  | "overview"
  | "monitor"
  | "sessions"
  | "model"
  | "usage"
  | "history"
  | "annual"
  | "network"
  | "resources"
  | "settings";

export type SeriesTone =
  | "haiku"
  | "sonnet"
  | "opus"
  | "fable"
  | "mythos"
  | "luna"
  | "codex"
  | "gpt"
  | "sol"
  | "astra"
  | "flashLite"
  | "flash"
  | "pro"
  | "ultra"
  | "olive"
  | "lemon"
  | "orchid"
  | "slate"
  | "neutral";

export type ModelFamily =
  | "Claude"
  | "Gemini"
  | "GPT"
  | "DeepSeek"
  | "Qwen"
  | "Kimi"
  | "GLM"
  | "MiniMax"
  | "Grok"
  | "Mistral"
  | "Llama";

export interface ModelRule {
  family: ModelFamily | null;
  short: string;
  tier: string;
  tone: SeriesTone;
}

export interface ToolRule {
  action: string | null;
  name: string;
  noun: string;
}

export type CollectionPhase = "starting" | "running" | "delayed" | "stopping" | "paused" | "failed";

export interface Calibration {
  phase: "idle" | "queued" | "discovering" | "indexing" | "complete" | "interrupted";
  found: number;
  checked: number;
  changed: number;
  failures: number;
  stamp: number;
  app: string;
}

export interface Comparison {
  time: number;
  missing: number;
}

export interface Policy {
  app: string;
  direction: "Up" | "Down" | "Both";
  model: string;
  session: string;
  project: string;
  keyword: string;
  action: "Ask" | "Block";
}

export interface HubConfig {
  enabled: boolean;
  port: number;
  dev: boolean;
  timeout: number;
  days: number;
  limit_mb: number;
  rules: Policy[];
  origins: string[];
}

export interface Review {
  id: number;
  deadline: number;
  rule: number;
  side: "Up" | "Down";
  app: string;
  model: string;
  session: string;
  host: string;
}

export interface HubState {
  config: HubConfig;
  state: string;
  pending: Review[];
  urls?: string[];
  stored?: number;
  indexBytes?: number;
}

export interface LinkPeer {
  id: number[];
  book: number[];
  name: string;
  system: string;
  paired: number;
  received: number | null;
  progress?: { received: number; total: number } | null;
  problem?: string | null;
}

export interface HistoryStatus {
  summary: string;
  computers: (SessionOrigin & {
    counted: boolean;
    text: string | null;
    notices: { text: string; action?: { id: string; label: string } }[];
  })[];
}

export interface LinkQuestion {
  id: string;
  title: string;
  detail: string;
  actions: { id: string; label: string }[];
}

export interface LinkState {
  questions?: LinkQuestion[];
  peers: LinkPeer[];
  own: number[] | null;
  name: string;
  liveWords: boolean | null;
  port: number | null;
  backup: { times: number[]; folder: string; available: boolean; problem?: string };
}

export interface HostState {
  questions?: LinkQuestion[];
  connection?: {
    name?: string;
    questions?: LinkQuestion[];
    peers?: LinkPeer[];
    problem?: string;
    liveWords?: boolean;
  } | null;
  build: string;
  collection: { state: CollectionPhase; issue: string | null };
  calibration: Calibration;
  compared: Comparison | null;
  gateway: HubState | null;
  evaluating: boolean;
  attention: number | null;
  ending: boolean;
}

export interface Pricing {
  stale: string[];
  unpriced: Record<string, number>;
}

export interface TokenRates {
  input: number;
  output: number;
  read?: number | null;
  write?: number | null;
  write1h?: number | null;
}

export interface ModelPrice {
  origin?: SessionOrigin;
  asOf?: number;
  standard: TokenRates;
  above?: number | null;
}

export interface UsageEstimate {
  input: number;
  output: number;
  priced: number;
}

export interface Stats {
  events: number;
  threads: number;
  models: number;
  minutes: number;
  sent: number;
  received: number;
  responses: number;
  missing: number;
  tools: number;
  mix: number[];
  bytes: number | null;
  input: number | null;
  output: number | null;
  cached: number | null;
  written: number | null;
  tokens: number | null;
  first: number | null;
  last: number | null;
  ttft: number | null;
  speed: number | null;
  unfinished?: number;
  estimate?: UsageEstimate | null;
}

export interface Breakdown {
  name: string;
  stats: Stats;
}

export interface SharedUsage {
  models: string[];
  messages: number[];
  bytes: number[];
}

export interface Point {
  start: number;
  end: number;
  stats: Stats;
  apps: Breakdown[];
  models: Breakdown[];
  shared?: SharedUsage[] | null;
}

/** A computer whose history a page can show. See Reach in src/history/store/read/reach.rs. */
export interface Computer {
  id: string;
  name: string;
  here: boolean;
  /** Up to when its history is here, in milliseconds. Null for this computer, and while nothing is known. */
  updated: number | null;
  state: "current" | "behind" | "incomplete";
}

export interface ScopeNote {
  text: string;
  place: "page" | "total" | "list" | "footer";
  settings?: "sources" | "computers";
  computer: string;
}

/** Up to when the numbers of a page are complete. The core writes every text of it. */
export interface Scope {
  /** The computers that count. */
  computers: SessionOrigin[];
  until: number | null;
  state: "complete" | "current" | "behind";
  label: string;
  /** Lines, the first of them repeats the label. */
  tip: string;
  notes: ScopeNote[];
  /** The computer that was asked for is not known. */
  unknown?: true;
}

export interface Coverage {
  scope?: Scope;
  /** Every known computer. Missing while this one is alone. */
  computers?: Computer[];
}

export type SessionOrigin = Pick<Computer, "id" | "name" | "here">;

export type SessionState = "Attention" | "Ready for input" | "Working" | "Quiet" | "Ended in error";

export interface SessionRow {
  /** Every computer that has events of it. */
  origins: SessionOrigin[];
  title?: string;
  thread: string;
  app: string;
  project: string;
  parent: string;
  model: string;
  status: string;
  state: SessionState;
  lastKind: string;
  turn: string;
  window: string;
  uncached: number | null;
  stats: Stats;
  lastStatusTime: number;
}

export interface SessionGroupPlaces {
  root: number;
  /** Largest first. */
  subagents: number[];
  attention: number;
  running: number;
  /** The whole family: the root with all its subagents. */
  stats?: Stats;
}

export interface SubagentUsage {
  total: Stats;
  /** On the same edges as the report's points. */
  points: Point[];
}

export interface Compared {
  time: number;
  since: number | null;
  sessions: number;
  missing: number;
  tokens: number;
  missingTokens: number;
  unitemized: number;
  gone: number;
  /** What the client counted and this history does not have, in the words of the core. */
  text?: string;
}

export interface Source {
  origin?: SessionOrigin;
  asOf?: number;
  app: string;
  status: string;
  scanned: number | null;
  files: number;
  failures: number;
  skipped: number;
  discovered: number;
  indexed: number;
  retained: number;
  vaultGaps: number;
  compared?: Compared | null;
}

export interface CollectorStatus {
  active: boolean;
  sources?: Source[];
  traffic?: string | null;
}

export interface EffortShare {
  name: string;
  stats: Stats;
  share: number;
  shade: number;
}

export interface ModelUsage {
  name: string;
  firstSeen: number | null;
  stats: Stats;
  bars: (number | null)[];
  apps: string[];
  ownPrice?: ModelPrice | null;
  listPrice?: ModelPrice | null;
  matrix: {
    agents: number[];
    efforts: number[];
    tokens: number[];
  };
  efforts: EffortShare[];
  projects: Breakdown[];
  /** Whether the responses that report both IDs have the same one twice. */
  identity: "same" | "different" | "unconfirmed";
  /** The pairs that the verdict is about: those that differ, or all of them when none does. */
  ids: { requested: string; returned: string; responses: number }[];
  /** What the subagents of a family used of this model. The main agent has the rest. */
  subagentStats?: Stats | null;
}

export interface Unitemized {
  since: number;
  runs: number;
  searches: number;
  itemized: number;
  searchUsd: number;
  usd: number | null;
  tokens: { read: number; write: number; output: number; new: number };
  cost: { read: number; write: number; output: number; new: number };
  bars: number[];
  models: { name: string; tokens: number; usd: number | null }[];
}

export interface DayChartSeries {
  name: string;
  tone: SeriesTone;
  family: ModelFamily | null;
  days: number;
  versions: [number, number][];
}

export interface DayChart {
  levels: number[];
  top: number;
  names: string[];
  leaders: number[][];
  amounts: (number | null)[];
  series: DayChartSeries[];
}

export interface UsageMilestone {
  value: number;
  time: number;
  bar: number;
  days: number;
}

export interface UsageChartSeries {
  name: string;
  tone: SeriesTone;
  family: ModelFamily | null;
  members: string[];
  total: number;
  joined: boolean;
  parts: number[];
}

export interface UsageChart {
  reading: "both" | "amount" | "share";
  totals: number[];
  series: UsageChartSeries[];
  joined: number[][];
  milestones: UsageMilestone[];
}

export interface MetricChart {
  days: DayChart;
  weekly: UsageChart;
  cumulative: UsageChart;
}

export interface RangeCharts {
  weeks: number[];
  active: number;
  streak: number;
  running?: Record<string, (number | null)[]> | null;
  apps: Record<string, MetricChart>;
  models: Record<string, MetricChart>;
}

export interface SessionInfo {
  fileBytes: number;
  asOf?: number | null;
  projectID?: string | null;
  projectPath?: string | null;
}

export interface Report extends Coverage {
  sessionInfo?: SessionInfo | null;
  stored: string;
  version: number;
  /** Number of kept session families. */
  threadCount: number;
  subagentCount?: number;
  /** Only in a family detail report. */
  subagents?: SubagentUsage | null;
  active: boolean;
  sources: Source[];
  total: Stats;
  points: Point[];
  weeklyPoints?: Point[] | null;
  charts?: RangeCharts | null;
  revision?: string | null;
  unchanged?: boolean | null;
  apps: Breakdown[];
  models: Breakdown[];
  shared?: SharedUsage[] | null;
  lost?: number | null;
  threads: SessionRow[];
  groups: SessionGroupPlaces[];
  modelUsage?: ModelUsage[] | null;
  pricing?: Pricing | null;
  unitemized?: Unitemized | null;
}

export interface OptionRow {
  app: string;
  project: string;
  model: string;
  window: string;
}

export interface EventUsage {
  total?: number | null;
  input?: number | null;
  output?: number | null;
  read?: number | null;
  write?: number | null;
  reasoning?: number | null;
}

export type EventId = string | number;

export interface ActivityEvent {
  origin?: SessionOrigin;
  /** The ID in the local log index, distinct from the ID in the call tree. */
  localEvent?: EventId | null;
  id: EventId;
  time: number;
  project: string;
  key: string;
  app: string;
  thread: string;
  parent: string;
  turn: string;
  root_turn: string;
  request: string;
  response_id: string;
  source_session: string;
  call: string;
  kind: string;
  label: string;
  model: string;
  requested: string;
  returned: string;
  observed: string;
  evidence: string;
  effort: string;
  fingerprint: string;
  version: string;
  provider: string;
  window?: string | null;
  bytes?: number | null;
  duration?: number | null;
  exit?: number | null;
  first_token_ms?: number | null;
  linked_response?: string | null;
  source_type?: string | null;
  link?: string | null;
  content?: string | null;
  started_at_ms?: number | null;
  source_line?: number | null;
  response_number?: number | null;
  parent_id?: EventId | null;
  incoming?: boolean | null;
  reported_total?: boolean | null;
  counted?: boolean | null;
  /** Bytes of each text block of a message. */
  blocks?: number[] | null;
  /** The running total that a usage counter in the log tells. */
  counter?: number | null;
  usage: EventUsage;
}

/** What the reported token counts leave out, and whether they add up. */
export interface TokenParts {
  inconsistent: boolean;
  uncached: number | null;
  other: number | null;
}

export interface DetailNode extends TokenParts {
  children: EventId[];
  elapsed: number | null;
  failed: boolean;
  inferred: boolean;
  /** Null when no logged content matches the filters. */
  sent: number | null;
  received: number | null;
  mix: number[];
}

/** One turn of a session, newest event first. */
export interface DetailResponse {
  running?: boolean;
  events: ActivityEvent[];
  /** One for each event, in their order. */
  nodes: DetailNode[];
  /** The events that have a row of their own on this page. */
  rows: EventId[];
  offset: number;
  count: number;
  turn?: string;
  number?: number;
  /** Events in the turns before and after this one. */
  older?: EventId | null;
  newer?: EventId | null;
  executions?: number;
  failures?: number;
  stats?: Stats;
  breakdown?: TokenParts;
  reasoning?: number | null;
  /** The selected range cuts the turn. */
  partial?: boolean;
  /** Responses are missing from the totals. */
  incomplete?: boolean;
  /** The rows are lines of the log rather than events of the index. */
  source?: boolean;
  lost?: number | null;
}

export interface TraceRequest {
  /** Empty for all of them. */
  computer?: string;
  app: string;
  thread: string;
  turn?: string;
  call?: string;
  start?: number;
  end?: number;
  offset?: number;
  anchor?: EventId;
  raw?: boolean;
  window?: string;
  direction?: string;
  content?: string;
}

export interface OverviewSeries {
  name: string;
  tone: SeriesTone;
}

export interface OverviewBarChart {
  series: { name: string; tone: SeriesTone; values: number[][] }[];
  totals: number[][];
  joined: number[];
}

export interface OverviewMetrics {
  tokens: OverviewBarChart;
  cost: OverviewBarChart;
  requests: OverviewBarChart;
  data: OverviewBarChart;
}

export interface OverviewGroupings {
  models: OverviewMetrics;
  apps: OverviewMetrics;
}

export interface TierTokens {
  name: string;
  model: string;
  tone: SeriesTone;
  tokens: number;
  share: number;
}

export interface OverviewTotal {
  input: number;
  output: number;
  cached: number;
  tokens: number;
  responses: number;
  unpriced: number;
  messages: [number, number];
  bytes: [number, number];
  usd: number;
}

export interface OverviewSession {
  origins: SessionOrigin[];
  title?: string;
  asOf?: number;
  app: string;
  thread: string;
  project: string;
  status: string;
  state: SessionState;
  last: number;
  minutes: number;
  tokens: number;
  subagents: number;
  running: number;
  usd: number;
  urgency: number;
}

export interface LimitBarItem {
  models: string;
  minutes: number;
  time: number;
  left: number;
  rest: number | null;
  resetsIn: number | null;
  emptyIn: number | null;
  state: "enough" | "short" | "critical";
  /** Who told this, once another computer is known. */
  computer?: string;
}

export interface LimitBar {
  name: string | null;
  models: string | null;
  limits: LimitBarItem[];
  least: number;
}

export interface ClientLimits {
  bars: (LimitBar | null)[];
  issue: string | null;
}

export interface OverviewPace {
  start: number;
  lines: { name: string; tone: SeriesTone; model: string; values: number[] }[];
  peak: { point: number; value: number } | null;
  known: number;
  totals: number[];
}

export interface OverviewReport extends Coverage {
  otherAccounts?: { app: string; key: string; computer: string; left: number; resetsIn: number | null }[];
  active: boolean;
  needsRestart: boolean;
  heartbeat: number;
  now: number;
  seen: number;
  pace: OverviewPace;
  behind?: Behind[];
  limits: Record<string, ClientLimits>;
  usage: {
    ranges: {
      total: OverviewTotal;
      tiers: TierTokens[];
      trends: { tokens: number[]; data: number[] };
    }[];
    charts: { days: OverviewGroupings; hours: OverviewGroupings };
    sessions: OverviewSession[];
  };
  lost?: number | null;
  pricing?: Pricing | null;
}

/** One sample of this PC. Windows tells no power or temperature without a driver. */
export interface PcReading {
  time: number;
  /** Shares of the whole processor. */
  cpu: number;
  agents: Record<string, { cpu: number; memory: number }>;
  /** Null when this PC has no counter for it. */
  gpu: number | null;
  gpuMemory: number | null;
  capacity: number;
  memory: number;
  swap: number;
  /** Normal, high, critical. */
  pressure: 1 | 2 | 4;
  /** Bytes per second. */
  download: number;
  upload: number;
  disk: { read: number; write: number } | null;
}

export interface LaneState {
  group: "needs" | "yours" | "working" | "quiet";
  phase:
    | "model"
    | "tool"
    | "agents"
    | "background"
    | "done"
    | "stalled"
    | "error"
    | "limit"
    | "question"
    | "approval";
  since: number;
  label: string;
  summary: string;
  tool: string;
  subagent: string;
  count: number;
  retry?: [number, number] | null;
  logged: boolean;
  marked: boolean;
  slow: boolean;
  usual?: [number, number, number] | null;
  late?: [number, number] | null;
}

export interface LiveTip {
  from: number;
  to?: number | null;
  start?: number | null;
  end?: number | null;
  wait?: number | null;
  parts?: [number, number][] | null;
  title?: string | null;
  lines?: string[] | null;
  failures?: string[] | null;
}

export interface LiveTurn {
  start: number;
  end?: number | null;
  responses: number;
  tools: number;
  failed: number;
  tokens: number;
  unpriced: number;
  usd: number;
  split: number[];
}

export interface LiveSubagent {
  id: string;
  name: string;
  time: number;
  state?: LaneState | null;
  tips: LiveTip[];
  cells: [number, number | null, number, number, number, number, number][];
  failures: number[];
}

export interface LiveTimeline {
  estimated: boolean;
  tokens: number;
  unpriced: number;
  usd: number;
  prompts: [number, string][];
  turns: LiveTurn[];
  cells: [number, number | null, number, number, number, number, number][];
  failures: number[];
  rest?: number | null;
  subagents: string[];
  crew: [number, number | null][];
  tips: LiveTip[];
  detail?: {
    kinds: { time: number; state?: LaneState | null; tips: LiveTip[] }[];
    agents: LiveSubagent[];
    hidden: number;
  } | null;
}

export interface LiveLane {
  origin?: SessionOrigin;
  /** Until when its computer told what it does. */
  asOf?: number;
  /** Nothing was heard of its computer for a minute, or agentsDash ended there. */
  stale?: boolean;
  closed?: boolean;
  /** What to add to a moment on its computer, whose clock can be wrong. */
  shift?: number;
  /** This version does not know the step that its computer names. */
  needsUpdate?: boolean;
  wordsHidden?: boolean;
  app: string;
  thread: string;
  title: string;
  project: string;
  branch: string;
  model: string;
  first: number;
  context: number;
  compaction?: number | null;
  state: LaneState;
  turn?: [number, number | null] | null;
  running: number;
  timeline?: LiveTimeline | null;
}

export interface LiveUsageAmounts {
  total: number;
  usual?: { column: number; total: number } | null;
  largest: number;
  unpriced: number;
  top: number;
  models: { name: string; tone: SeriesTone; total: number }[];
  columns: { start: number; total: number; parts: [number, number][] }[];
}

export interface LiveTimeData {
  step: number;
  columns: [number, number, number, number, number, number][];
  spent: [number, number, number, number, number];
  sessions: number;
  waits: { count: number; total: number; longest: number };
  usual: number[] | null;
  /** How long nothing showed in half of the answers, and how many times the usual where that is worth a word. */
  thought: { now: number; above: number | null } | null;
  writing: "commands" | "replies" | "both" | null;
  /** Changes to files. */
  changes: number;
  /** What ran on this PC, the longest first. */
  programs: [string, number][];
  verdict:
    | { kinds: { kinds: [number, number][]; usual: number | null } }
    | { you: { sessions: number; since: number } }
    | { nobody: object }
    | { answer: object };
}

/** A computer whose latest minutes are not in the charts yet. */
export interface Behind {
  id: string;
  name: string;
  until: number;
}

export interface LiveReport extends Coverage {
  behind?: Behind[];
  liveWords?: boolean;
  active: boolean;
  needsRestart: boolean;
  heartbeat: number;
  now: number;
  seen: number;
  start: number;
  needs: number | null;
  lanes: LiveLane[];
  time?: LiveTimeData | null;
  usage?: {
    step: number;
    tokens: LiveUsageAmounts;
    cost?: LiveUsageAmounts | null;
  } | null;
  columns: [number, string, number][];
  lost?: number | null;
  pricing?: Pricing | null;
}

export interface LimitSize {
  tokens: number;
  usd: number;
  used: number;
  range?: [number, number][] | null;
  readings: number;
}

export interface UsageLimit {
  models: string;
  plan: string;
  baseline: number;
  endsAtChange: boolean;
  minutes: number;
  start: number;
  end: number;
  resets: number;
  main: boolean;
  current: boolean;
  used: number;
  size: LimitSize | null;
  /** Why the size can be larger: a computer that nobody waits for. */
  atLeast?: string;
  /** What each computer used of the limit that runs now. One whose account is unknown is missing. */
  split?: { computer: string; tokens: number; usd: number }[];
  // [time, used, way]
  curve: [number, number, number][];
}

export interface UsageLeft {
  models: string;
  minutes: number;
  main: boolean;
  used: number;
  resets: number | null;
}

export interface UsageChange {
  at: number;
  before: string;
  after: string;
  previous: number;
  baseline: number;
  fresh: boolean;
  blocked: boolean;
  action: string;
}

export interface UsageTrendPoint {
  time: number;
  used: number;
  size: { tokens: number; usd: number; tokenChange: number | null; usdChange: number | null } | null;
}

export interface UsageAgent {
  /** Up to when the use of the account is known, and who has more of it. */
  until?: number;
  behind?: string;
  origins?: SessionOrigin[];
  asOf?: number;
  app: string;
  key: string;
  account: string;
  plan: string;
  change: UsageChange | null;
  historyMedian: { tokens: number; usd: number; count: number } | null;
  /** Matching usage and percentage points across resets on this plan. */
  trailing: { start: number; needed: number; used: number; tokens: number; usd: number; size: LimitSize | null; atLeast?: string } | null;
  trend: UsageTrendPoint[];
  signed: boolean;
  issue: string | null;
  credits: { title: string; expires: number | null }[];
  left: UsageLeft[];
  limits: UsageLimit[];
  // [start, length, tokens, usd]
  slots: [number, number, number, number][];
}

export interface UsagePast {
  app: string;
  key: string;
  account: string;
  plan: string;
  comparable: boolean;
  start: number;
  end: number;
  used: number;
  tokens: number;
  usd: number;
  size: LimitSize | null;
  atLeast?: string;
  current: boolean;
}

export interface LimitsReport extends Coverage {
  /** Instead of a size when no token of the limit is known. */
  noMatch?: string;
  now: number;
  start: number;
  end: number;
  agents: UsageAgent[];
  past: UsagePast[];
  pricing?: Pricing | null;
}

export interface WorkHoursReport {
  // 7 weekdays (Mon..Sun) x 24 hours
  cells: [number, number][];
  levels: number[];
  top: number;
  total: number;
  peak: number | null;
  day: number | null;
  since: number | null;
}

export interface SocketRow {
  app: string;
  process: string;
  pid: number;
  address: string;
  port: number;
  transport: string;
  sent: number | null;
  received: number | null;
}

export interface Flow {
  providerTokens: number | null;
  id: number;
  ts: number;
  port: number;
  code: number;
  sent: number;
  received: number;
  upload: number;
  download: number;
  delivered: number;
  elapsed: number;
  event: EventId;
  hasUp: number;
  hasDown: number;
  app: string;
  model: string;
  returned: string;
  session: string;
  project: string;
  run: string;
  host: string;
  ip: string;
  endpoint: string;
  response: string;
  status: string;
  detail: string;
  link: string;
  decisions: string;
}

export interface FlowPage {
  count: number;
  sent: number;
  received: number;
  hosts: number;
  ips: number;
  linked: number;
  records: Flow[];
}

export interface WireSeries extends Coverage {
  count: number;
  sent: number;
  received: number;
  values: number[];
  counts: number[];
  charts: RangeCharts;
}

export interface BodyChunk {
  text: string;
  next: number;
  size: number;
}

export type HistoryRangeKey = "24h" | "7d" | "30d" | "3mo" | "6mo" | "1yr" | "2yr" | "5yr";

export interface PageFilterState {
  minutes: number;
  app: string;
  project: string;
  model: string;
  window: string;
  content: string;
  direction: string;
  /** Empty for all computers, "here" for this one, or the identifier of another one. */
  computer: string;
}

export interface ScopePayload {
  /** As in the filters. */
  computer?: string;
  sessionDetail?: boolean;
  /** With a session detail: the session named by `thread` with all its subagents. */
  family?: boolean;
  prices?: boolean;
  app?: string;
  project?: string;
  model?: string;
  window?: string;
  content?: string;
  direction?: string;
  search?: string;
  state?: string;
  thread?: string;
  signal?: string;
  history?: "range" | "hours" | "recent" | "sessions" | "models";
  charts?: boolean;
  sessionOrder?: { column: string; ascending: boolean };
  revision?: string;
  unpriced?: Record<string, number>;
  calendar?: boolean;
  cumulative?: boolean;
  log?: boolean;
  offset?: number;
  edges?: number[];
  bar?: number;
  calendarWeeks?: boolean;
  context?: number[];
}
