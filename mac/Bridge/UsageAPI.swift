import Foundation

actor UsageReader {
    private struct Issue: Decodable { let error: String }

    func read() throws -> LimitsReport {
        try Task.checkCancellation()
        guard let raw = agentsdash_usage() else { throw Bridge.Failure(message: "No usage report.") }
        defer { agentsdash_free(raw) }
        try Task.checkCancellation()
        let bytes = Data(bytes: raw, count: strlen(raw))
        let decoder = JSONDecoder()
        do { return try decoder.decode(LimitsReport.self, from: bytes) }
        catch {
            if let issue = try? decoder.decode(Issue.self, from: bytes) {
                throw Bridge.Failure(message: issue.error)
            }
            throw error
        }
    }
}

extension ADAmount {
    func times(_ factor: Double) -> Self { Self(tokens: tokens * factor, usd: usd * factor) }
}

extension ADPoint: @retroactive Decodable {
    public init(from decoder: Decoder) throws {
        var row = try decoder.unkeyedContainer()
        self.init(time: try row.decode(Int.self), used: try row.decode(Double.self), way: try row.decode(UInt8.self))
    }
    var filled: Bool { way > 0 }
    var met: Bool { way == 2 }
}

extension ADSlot: @retroactive Decodable {
    public init(from decoder: Decoder) throws {
        var row = try decoder.unkeyedContainer()
        self.init(start: try row.decode(Int.self), length: try row.decode(Int.self),
                  amount: ADAmount(tokens: try row.decode(Double.self), usd: try row.decode(Double.self)))
    }
}

struct LimitsReport: Decodable, Sendable {
    typealias Amount = ADAmount
    typealias Point = ADPoint
    typealias Slot = ADSlot
    struct Size: Decodable, Sendable {
        let tokens, usd, used: Double
        // The smallest and the largest size by parts of the limit, each as tokens and dollars.
        let range: [[Double]]?
        let readings: Int
        var amount: Amount { Amount(tokens: tokens, usd: usd) }
        var span: [Amount]? { range?.map { Amount(tokens: $0[0], usd: $0[1]) } }
    }
    // Matching usage and percentage points across resets on the same plan.
    struct Trailing: Decodable, Sendable {
        let start: Int
        let needed, used, tokens, usd: Double
        let size: Size?
        // Why the size can be larger: a computer that nobody waits for.
        var atLeast: String?
        var amount: Amount { Amount(tokens: tokens, usd: usd) }
    }
    struct LastEstimate: Decodable, Sendable {
        let time: Int
        let tokens, usd: Double
        let atLeast: String?
        var amount: Amount { Amount(tokens: tokens, usd: usd) }
    }
    struct TrendPoint: Decodable, Sendable {
        let time: Int
        let used: Double
        let size: TrendSize?
    }
    struct TrendSize: Decodable, Sendable {
        let tokens, usd: Double
        let tokenChange, usdChange: Double?
        var amount: Amount { Amount(tokens: tokens, usd: usd) }
    }
    // One stretch of the same allowance. A plan can change before a reset.
    struct Limit: Decodable, Sendable {
        let models, plan: String
        let minutes, start, end, resets: Int
        // The weekly limit of the main models.
        let main, current, endsAtChange: Bool
        let used, baseline: Double
        // Readings have one decimal place. Preserve it when comparing a change with 10 points.
        var consumed: Double { max(0, ((used - baseline) * 10).rounded() / 10) }
        let size: Size?
        var atLeast: String?
        let curve: [Point]
        // Current main limit only. Exclude unknown accounts and omit single-computer splits.
        var split: [Share]?
        var origin: SessionOrigin?
        var asOf: Int?
    }
    struct Share: Decodable, Sendable {
        let computer: String
        let tokens, usd: Double
    }
    struct Change: Decodable, Sendable {
        let at: Int
        let before, after, action: String
        let previous, baseline: Double
        let fresh, blocked: Bool
    }
    struct HistoryMedian: Decodable, Sendable {
        let tokens, usd: Double
        let count: Int
        var amount: Amount { Amount(tokens: tokens, usd: usd) }
    }
    struct Left: Decodable, Sendable {
        let models: String
        let minutes: Int
        let main: Bool
        let used: Double
        let resets: Int?
        var origin: SessionOrigin?
        var asOf: Int?
        var share: Double { min(100, max(0, 100 - used)) }
    }
    struct Credit: Decodable, Sendable {
        let title: String
        let expires: Int?
    }
    // An account that was left stays while the chart has a limit of it.
    struct Agent: Decodable, Sendable, Identifiable {
        // Use the key for identity. The email can be empty.
        let app, key, account, plan: String
        let signed: Bool
        let issue: String?
        var until: Int?
        var behind: String?
        let credits: [Credit]
        let left: [Left]
        let limits: [Limit]
        let slots: [Slot]
        let change: Change?
        let historyMedian: HistoryMedian?
        let trailing: Trailing?
        var lastEstimate: LastEstimate?
        let trend: [TrendPoint]
        var origin: SessionOrigin?
        var asOf: Int?
        var id: String { app + "|" + key }
    }
    struct Past: Decodable, Sendable, Identifiable {
        let app, key, account, plan: String
        let start, end: Int
        let used, tokens, usd: Double
        let size: Size?
        var atLeast: String?
        let current, comparable: Bool
        var agent: String { app + "|" + key }
        var id: String { agent + "|\(start)|" + plan }
    }
    let now, start, end: Int
    let agents: [Agent]
    let past: [Past]
    let pricing: Pricing?
    var computers: [Computer]?
    var scope: ReportScope?
    // Instead of a size when no token of the limit is known.
    var noMatch: String?
}

extension LimitsReport.Limit {
    func used(at time: Int) -> Double? {
        let value = agentsdash_used(curve, curve.count, time)
        return value.isNaN ? nil : value
    }
}

extension LimitsReport.Agent {
    // The two main limits of a client share their models.
    private var models: String { left.first { $0.main }?.models ?? limits.first { $0.main }?.models ?? "" }
    var main: [LimitsReport.Limit] { limits.filter(\.main) }
    var short: [LimitsReport.Limit] { limits.filter { !$0.main && $0.models == models && $0.minutes < 1440 } }
    // Weekly limits of some models only.
    var some: [LimitsReport.Limit] { limits.filter { $0.models != models && $0.minutes >= 1440 } }

    // Over whole bars, so a sum is that of what is drawn.
    func spent(_ from: Int, _ until: Int) -> LimitsReport.Amount {
        agentsdash_bars(slots, slots.count, from, until).amount
    }

    func drop(_ from: Int, _ until: Int) -> Double? {
        // Percentages on different allowances have different denominators.
        let limits = main
        guard !limits.contains(where: { $0.endsAtChange && from < $0.end && $0.end < until }) else { return nil }
        let value = limits.reduce(Double.nan) { total, limit in
            agentsdash_add_drop(total, limit.curve, limit.curve.count, from, until)
        }
        return value.isNaN ? nil : value
    }

    var running: LimitsReport.Limit? { main.last(where: \.current) }
    var previous: LimitsReport.Limit? {
        guard let change else { return nil }
        return main.last { $0.endsAtChange && $0.end == change.at }
    }
}
