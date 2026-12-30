struct UsageEstimate: Decodable, Sendable, Equatable {
    let input, output: Double
    let priced: Int
}
// Cases follow the order of Stats.mix. The content filter sends their names to the helper.
enum ContentClass: String, CaseIterable {
    case prompt = "Prompt"
    case images = "Images"
    case files = "Files"
    case search = "Search"
    case git = "Git"
    case commands = "Commands"
    case tools = "Tools"
    case other = "Other"
}
struct Stats: Decodable, Sendable, Equatable {
    let events, threads, models, minutes, sent, received, responses, missing, tools: Int
    let mix: [Int]
    let bytes, input, output, cached, written, tokens, first, last, ttft: Int?
    let speed: Double?
    // Responses of which the log only has the count from their start.
    var unfinished = 0
    var estimate: UsageEstimate?

    var outputNote: String? {
        unfinished == 0 ? nil
            : "\(countLabel(unfinished, "response")) without a final output count. The real output and cost are higher."
    }
}
struct Breakdown: Decodable, Identifiable, Sendable, Equatable {
    let name: String
    let stats: Stats
    var id: String { name }
}

// What one turn gave to several models. The row of each counts all of it, so whoever joins rows of these
// models takes out what the group would count twice. Messages and bytes are sent, then received.
struct SharedUsage: Decodable, Sendable, Equatable {
    static let note = "One message can count for several models. Totals count it once."

    let models: [String]
    let messages, bytes: [Int]

    // How many times too often the rows of each group count it.
    static func repeats<Group: Hashable>(_ models: [String], by group: (String) -> Group) -> [Group: Int] {
        Dictionary(models.map { (group($0), 1) }, uniquingKeysWith: +).compactMapValues { $0 > 1 ? $0 - 1 : nil }
    }
}

struct Point: Decodable, Identifiable, Sendable, Equatable {
    let start, end: Int
    let stats: Stats
    let apps, models: [Breakdown]
    let shared: [SharedUsage]?
    var id: Int { start }
}
struct SessionInfo: Decodable, Sendable, Equatable {
    let fileBytes: Int
    let projectPath, projectID: String?
    var asOf: Int?
}

struct SessionRow: Decodable, Identifiable, Sendable, Equatable {
    let thread, app, project, parent, model, status, lastKind, turn, window: String
    // Input tokens that no cache served or stored, when the log tells.
    let uncached: Int?
    let stats: Stats
    let lastStatusTime: Int
    // Every computer that has events of it.
    var origins: [SessionOrigin]
    var title: String?
    // Attention, Ready for input, Working, Quiet or Ended in error.
    var state: String
    var isLocal: Bool { origins.contains(where: \.here) }
    var id: String { app + "/" + thread }
}

struct Source: Decodable, Identifiable, Sendable, Equatable {
    let app, status: String
    let scanned: Int?
    let files, failures, skipped, discovered, indexed, retained, vaultGaps: Int
    // Null before the first comparison and for a client without totals. Only collector-status has it.
    let compared: Compared?
    var origin: SessionOrigin?
    var asOf: Int?
    var id: String { (origin.map { $0.id + "/" } ?? "") + app }
    func name(among sources: [Source]) -> String {
        let name = agentName(app)
        guard let origin, sources.contains(where: { $0.origin?.here == false }) else { return name }
        return name + " · " + origin.name
    }
}
// How the index stood against the totals that a client keeps itself.
struct Compared: Decodable, Sendable, Equatable {
    let time: Int
    // When the client first told a total. Null when its totals reach back to its first session.
    let since: Int?
    // Sessions with a total, and those of them that the index misses.
    let sessions, missing: Int
    // What the client counted in all of them, the part that the index misses, and the part in no log.
    let tokens, missingTokens, unitemized: Int
    // Sessions without any log, which cannot be compared.
    let gone: Int
    // What the client counted and this history does not have, in the words of the helper.
    var text: String?
}
struct ModelUsage: Decodable, Identifiable, Sendable, Equatable {
    struct IDs: Decodable, Sendable, Equatable {
        let requested, returned: String
        let responses: Int
    }
    // Dollars by the columns of the cost table.
    struct Matrix: Decodable, Sendable, Equatable {
        // Main sessions and subagents. Low to max effort. Cache reads and writes, output and new input.
        let agents, efforts, tokens: [Double]
        var columns: [Double] { agents + efforts + tokens }
    }
    let name: String
    // The first local record of this model in any range, app or project. Null during an index upgrade.
    let firstSeen: Int?
    let stats: Stats
    // Tokens for each of UsagePeriods.bars. A bar without usage is null.
    let bars: [Int?]
    let apps: [String]
    var ownPrice, listPrice: ModelPrice?
    // All zero without a price.
    let matrix: Matrix
    // The part of `stats` that subagents used, in a detail report of a session with them. Null without any.
    var subagentStats: Stats?
    let efforts: [EffortShare]
    let projects: [Breakdown]
    let identity: Identity
    // The pairs of requested and returned IDs that the note on `identity` names.
    let ids: [IDs]
    var id: String { name }
}
// What Claude Code counted in its runs beyond the responses in its logs. No other number has it.
struct Unitemized: Decodable, Sendable, Equatable {
    struct Parts<Value: Decodable & Sendable & Equatable>: Decodable, Sendable, Equatable {
        let read, write, output, new: Value
    }
    struct Model: Decodable, Identifiable, Sendable, Equatable {
        let name: String
        let tokens: Int
        let usd: Double?
        var id: String { name }
    }
    // When Claude Code first told the total of a run.
    let since: Int
    let runs, searches: Int
    // Dollars of the responses of Claude Code in the same range, and of the web searches in `usd`.
    let itemized, searchUsd: Double
    // Null without a price for any of the models.
    let usd: Double?
    let tokens: Parts<Int>
    let cost: Parts<Double>
    // Tokens for each of UsagePeriods.bars.
    let bars: [Int]
    let models: [Model]
}
struct EvaluationUsage: Decodable, Sendable, Equatable {
    let requests, tokens, sent, received, missing, unpriced, combinedTokens, sessionMissing: Int
    let combinedWireBytes, wireMissing: Int?
    let cost: Double?
}
struct Report: Decodable, Sendable, Equatable {
    var evaluation: EvaluationUsage?
    // Changes exactly when the collector stores or removes events.
    var stored: String
    let version, threadCount: Int
    // Subagent rows in the families that `threadCount` counts. Missing in reports from before families.
    let subagentCount: Int?
    var active: Bool
    var sources: [Source]
    let total: Stats
    var points: [Point]
    var weeklyPoints: [Point]?
    // Only of a History range.
    var charts: RangeCharts?
    let revision: String?
    var unchanged: Bool?
    let incremental: Bool?
    var apps, models: [Breakdown]
    // Beside `apps` and `models`. Missing without a turn of several models.
    var shared: [SharedUsage]?
    // Events that the numbers miss. Only there when there are any.
    var lost: Int?
    var threads: [SessionRow]
    let groups: [SessionGroupPlaces]
    let evidence: [Signal]
    let modelUsage: [ModelUsage]?
    var sessionInfo: SessionInfo?
    // What the subagents of a detail report with `family` used. The main agent has the rest.
    var subagents: SubagentUsage?
    var pricing: Pricing?
    // Populated alongside `modelUsage`.
    let unitemized: Unitemized?
    // Missing while only this one is known.
    var computers: [Computer]?
    var scope: ReportScope?
}
struct SubagentUsage: Decodable, Sendable, Equatable {
    let total: Stats
    // On the edges of `Report.points`.
    let points: [Point]
}
// What the helper sends for a revision that still holds: the state around the numbers, without them.
struct UnchangedReport: Decodable, Sendable {
    let evaluation: EvaluationUsage?
    let stored: String
    let version: Int
    let active: Bool
    let sources: [Source]
    let revision: String
    let lost: Int?
    let pricing: Pricing?
    let computers: [Computer]?
    var scope: ReportScope?
}
enum ReportReply: Decodable, Sendable {
    case full(Report)
    case unchanged(UnchangedReport)

    private enum Key: String, CodingKey { case unchanged }
    init(from decoder: Decoder) throws {
        let keys = try decoder.container(keyedBy: Key.self)
        self = try keys.decodeIfPresent(Bool.self, forKey: .unchanged) == true
            ? .unchanged(UnchangedReport(from: decoder)) : .full(Report(from: decoder))
    }
    var version: Int {
        switch self {
        case .full(let report): report.version
        case .unchanged(let fresh): fresh.version
        }
    }
    var stored: String {
        switch self {
        case .full(let report): report.stored
        case .unchanged(let fresh): fresh.stored
        }
    }
    var computers: [Computer]? {
        switch self {
        case .full(let report): report.computers
        case .unchanged(let fresh): fresh.computers
        }
    }
    var scope: ReportScope? {
        switch self {
        case .full(let report): report.scope
        case .unchanged(let fresh): fresh.scope
        }
    }
}
extension Report {
    // Whether the page that shows this report looks the same with another one. `stored`, `unchanged`
    // and `pricing` only tell how the numbers were read. AppState publishes `computers` and `scope` on its own.
    func draws(as other: Report?, points drawn: Bool = true) -> Bool {
        guard var other else { return false }
        other.stored = stored
        other.unchanged = unchanged
        other.pricing = pricing
        other.computers = computers
        other.scope = scope
        if !drawn { other.points = points }
        return self == other
    }
    func renewed(by fresh: UnchangedReport) -> Report {
        var next = self
        next.evaluation = fresh.evaluation
        next.stored = fresh.stored
        next.active = fresh.active
        next.sources = fresh.sources
        next.lost = fresh.lost ?? lost
        next.pricing = fresh.pricing
        next.computers = fresh.computers
        next.scope = fresh.scope
        next.unchanged = true
        return next
    }
}
struct Signal: Decodable, Identifiable, Sendable, Equatable {
    let key, app, requested, returned, observed, version, fingerprint, provider: String
    let stats: Stats
    var id: String { key }
}

struct OptionRow: Decodable, Sendable { let app, project, model, window: String }
struct Usage: Codable, Sendable {
    let total, input, output, read, write, reasoning: Int?
}
struct Event: Codable, Identifiable, Sendable {
    let id: EventName
    let time: Int
    let project, key: String
    let app, thread, parent, turn, root_turn, request, response_id, source_session, call, kind, label: String
    let model, requested, returned, observed, evidence, effort, fingerprint, version, provider: String
    let window: String?
    let bytes, duration, exit, first_token_ms: Int?
    var linked_response, source_type, link, content: String?
    var started_at_ms, source_line, response_number: Int?
    var parent_id: EventName?
    var incoming, reported_total, counted: Bool?
    var blocks: [Int]?
    var counter: Int?
    let usage: Usage
    var origin: SessionOrigin?
    var localEvent: Int?

    // The ID is the same on every computer. Only the local number can address a log or gateway record.
    var localID: Int? { origin?.here == true ? localEvent : nil }
}
struct Timeline: Decodable, Sendable {
    let events: [Event]
    let more: Bool
    let offset: Int
}
struct Preview: Decodable, Sendable {
    let text: String
    let truncated: Bool
}

struct Trace: Encodable, Identifiable, Equatable, Sendable {
    var app: String
    var thread: String
    var turn = "", call = ""
    var start = 0, end = 0, offset = 0
    var anchor = EventName.none
    var raw = false
    var window = "", direction = "", content = ""
    // Empty for all computers.
    var computer = ""
    var id: String { computer + "/\(app):\(thread):\(anchor):\(start)" }

    func unfiltered(anchor: EventName = .none) -> Trace {
        Trace(app: app, thread: thread, anchor: anchor, computer: computer)
    }
}
struct Scope: Encodable, Equatable, Sendable {
    // For dollars at the saved prices.
    var prices: Bool?
    var sessionDetail: Bool?
    // A detail report of the session with all its subagents.
    var family: Bool?
    var app = "", project = "", model = "", window = "", content = "", direction = ""
    // Whose statistics: empty for all computers, Computer.this or an identifier. No filter among `choices`,
    // so it stays when they are cleared.
    var computer = ""
    var search = "", state = "", thread = "", signal = ""
    enum History: String, Encodable, Sendable { case range, hours, recent, sessions, models }
    var history: History?
    var charts = false
    var sessionOrder: SessionOrder?
    // Both from the last answer. Without news, there are no models in the next one.
    var revision: String?
    var unpriced: [String: Int]?
    var calendar = false, cumulative = false, log = false
    var offset = 0
    var edges = [Int]()
    // Model bars use either a fixed number of intervals or local calendar weeks.
    var bar = 0
    var calendarWeeks: Bool?
    var context: [Int]?
    var choices: [WritableKeyPath<Scope, String>] { [\.app, \.project, \.model, \.window, \.content, \.direction] }
}
