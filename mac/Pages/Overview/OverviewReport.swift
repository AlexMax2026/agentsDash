import Foundation

struct OverviewScope: Encodable, Sendable {
    let prices = true
    // Where each of HistoryRange.recent starts. All of them end now.
    let ranges: [Int]
    let days, hours, month: [Int]
    let computer: String

    init(at now: Date, computer: String = "") {
        self.computer = computer
        days = HistoryRange.week.edges(at: now)
        hours = HistoryRange.day.edges(at: now)
        month = HistoryRange.month.edges(at: now)
        ranges = [hours[0], days[0], month[0]]
    }
}

// Pairs are ordered input, then output.
struct OverviewReport: Decodable, Sendable {
    let active, needsRestart: Bool
    // Nothing is known about the time between `seen` and `now`.
    let heartbeat, now, seen: Int
    let pace: OverviewPace
    let activity: Activity

    struct Activity: Decodable, Sendable {
        let models, apps: Choices
        subscript(selection: OverviewSelection) -> Focus {
            let choices = selection.grouping == .model ? models : apps
            return switch selection.metric {
            case .tokens: choices.tokens
            case .cost: choices.cost
            case .requests: choices.requests
            case .data: choices.data
            }
        }
    }
    struct Choices: Decodable, Sendable { let tokens, cost, requests, data: Focus }
    struct Focus: Decodable, Sendable {
        let pace: OverviewPace
        let ranges: [Distribution]
    }
    struct Distribution: Decodable, Sendable {
        let amount: Double
        let trend: [Double]
        let tiers: [OverviewBand]
    }
    // Codex needs a transcript with limits. Other apps need one successful query.
    let limits: [String: ClientLimits]
    let usage: Usage
    // Omitted when no events are missing.
    let lost: Int?
    let pricing: Pricing?
    let computers: [Computer]?
    var scope: ReportScope?
    // Computers whose latest minutes `pace` does not have yet.
    var behind: [LiveReport.Behind]?
    struct OtherAccount: Decodable, Sendable {
        let app, key, computer: String
        let left: Double
        let resetsIn: Int?
        var id: String { app + "|" + key }

        func label(_ computers: [Computer]) -> String {
            let name = computers.first { $0.id == computer }?.name
            let owner = name.map { " on " + $0 } ?? ""
            let reset = resetsIn.map { ", resets in " + timeLeft($0) } ?? ""
            return agentName(app) + owner + ": " + percentText(left * 100) + " left" + reset
        }
    }
    var otherAccounts: [OtherAccount]?

    // A missing local heartbeat must never hide usage received from another computer.
    var awaitingFirstSession: Bool {
        seen == 0 && limits.isEmpty && otherAccounts?.isEmpty != false && pace.lines.isEmpty && usage.sessions.isEmpty
            && usage.ranges.allSatisfy { range in
                let total = range.total
                return total.tokens == 0 && total.responses == 0 && total.messages.allSatisfy { $0 == 0 }
                    && total.bytes.allSatisfy { $0 == 0 } && total.usd == 0
            }
    }

    struct Usage: Decodable, Sendable {
        let ranges: [Range]
        let charts: Charts
        let sessions: [Session]
    }

    struct Charts: Decodable, Sendable { let days, hours: Groupings }

    struct Groupings: Decodable, Sendable {
        let models, apps: Metrics
        subscript(grouping: OverviewSelection.Grouping) -> Metrics { grouping == .model ? models : apps }
    }

    struct Metrics: Decodable, Sendable {
        let tokens, cost, requests, data: OverviewBars.Chart
        subscript(metric: OverviewSelection.Metric) -> OverviewBars.Chart {
            switch metric {
            case .tokens: tokens
            case .cost: cost
            case .requests: requests
            case .data: data
            }
        }
    }

    struct Range: Decodable, Sendable {
        let total: Total
        let trends: Trends

        struct Trends: Decodable, Sendable {
            let tokens, data: [Int]
        }
    }

    struct Total: Decodable, Sendable {
        let input, output, cached, tokens, responses, unpriced: Int
        let messages, bytes: [Int]
        let usd: Double
    }

    struct Session: Decodable, Identifiable, Sendable {
        let app, thread, project, status: String
        let last, minutes, tokens, messages, bytes, subagents, running: Int
        func amount(_ metric: OverviewSelection.Metric) -> Double {
            switch metric {
            case .tokens: Double(tokens)
            case .cost: usd
            case .requests: Double(messages)
            case .data: Double(bytes)
            }
        }
        let usd: Double
        // Zero needs the user most.
        let urgency: Int
        var origins: [SessionOrigin]
        var title: String?
        var asOf: Int?
        var state: String
        var id: String { app + "/" + thread }
    }
}

struct OverviewSelection: Codable, Equatable {
    enum Grouping: String, Codable, CaseIterable { case model = "Model", app = "App" }
    enum Metric: String, Codable, CaseIterable {
        case tokens = "Tokens", cost = "Cost", requests = "Request I/O", data = "Data I/O"
    }
    enum Sort: String, Codable, CaseIterable {
        case status = "Status", recent = "Recent", time = "Time", metric = "Metric"

        init(from decoder: Decoder) throws {
            let container = try decoder.singleValueContainer()
            let key = try container.decode(String.self)
            if key == "Cost" || key == "Tokens" { self = .metric; return }
            guard let sort = Self(rawValue: key) else {
                throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unknown session order")
            }
            self = sort
        }
    }

    var range = HistoryRange.week
    var grouping = Grouping.model
    var metric = Metric.tokens
    private(set) var sort = Sort.recent
    private(set) var ascending = false
    // One of `states`. Nil lists every session.
    var state: String?
    static let states = ["Attention", "Ready for input", "Working"]

    mutating func sort(by next: Sort) {
        ascending = sort == next && !ascending
        sort = next
    }

    func listed(_ sessions: [OverviewReport.Session]) -> [OverviewReport.Session] {
        let rows = sessions.filter { state == nil || $0.state == state }
        let sorted = rows.sorted { a, b in
            func first(_ x: Double, _ y: Double) -> Bool { x == y ? a.last > b.last : x > y }
            return switch sort {
            case .status: first(-Double(a.urgency), -Double(b.urgency))
            case .recent: a.last > b.last
            case .metric: first(a.amount(metric), b.amount(metric))
            case .time: first(Double(a.minutes), Double(b.minutes))
            }
        }
        return ascending ? sorted.reversed() : sorted
    }
}

struct OverviewBand: Decodable, Identifiable, Sendable {
    let name, model: String
    let tone: SeriesTone
    let amount: Double
    let share: Double
    var id: String { name }
    var title: String { agentName(name).known }
    var percentage: String {
        if share == 1 { return "100%" }
        if share >= 0.9995 { return ">99.9%" }
        if share < 0.0001 { return "<0.01%" }
        return share.formatted(.percent.precision(.fractionLength(share < 0.01 ? 2 : 1)))
    }
}

// Input and output share a slot on opposite sides of zero.
struct OverviewBars {
    struct Chart: Decodable, Sendable {
        struct Row: Decodable, Sendable {
            let series: OverviewSeries
            let values: [[Double]]

            private enum Key: String, CodingKey { case values }

            init(from decoder: Decoder) throws {
                series = try OverviewSeries(from: decoder)
                values = try decoder.container(keyedBy: Key.self).decode([[Double]].self, forKey: .values)
            }
        }
        // From the baseline outwards, in the fixed order of the families.
        let series: [Row]
        // Each message counts once here, even when several series have it.
        let totals: [[Double]]
        // The bars in which a message counts for several models.
        let joined: Set<Int>
    }

    let starts: [Int]
    let mirrored: Bool
    let series: [OverviewSeries]
    private let values: [OverviewSeries: [[Double]]]
    private let totals: [[Double]]
    private let joined: Set<Int>

    init(_ groupings: OverviewReport.Groupings, edges: [Int], selection: OverviewSelection) {
        let chart = groupings[selection.grouping][selection.metric]
        starts = Array(edges.dropLast())
        mirrored = chart.totals.count == 2
        series = chart.series.map(\.series)
        values = Dictionary(uniqueKeysWithValues: chart.series.map { ($0.series, $0.values) })
        (totals, joined) = (chart.totals, chart.joined)
    }

    func value(_ series: OverviewSeries, at slot: Int, side: Int = 0) -> Double { values[series]?[side][slot] ?? 0 }
    func total(at slot: Int, side: Int = 0) -> Double { totals[side][slot] }
    func height(_ series: OverviewSeries, at slot: Int, side: Int = 0) -> Double {
        let sum = self.series.reduce(0) { $0 + value($1, at: slot, side: side) }
        return sum > 0 ? value(series, at: slot, side: side) / sum * total(at: slot, side: side) : 0
    }
    func joins(at slot: Int) -> Bool { joined.contains(slot) }
    func sum(side: Int = 0) -> Double { starts.indices.reduce(0) { $0 + total(at: $1, side: side) } }
    func peak(side: Int = 0) -> Double { starts.indices.map { total(at: $0, side: side) }.max() ?? 0 }

    var ranked: [(series: OverviewSeries, amount: Double)] {
        series.map { item in
            (item, starts.indices.reduce(0.0) { sum, slot in
                sum + value(item, at: slot) + (mirrored ? value(item, at: slot, side: 1) : 0)
            })
        }.sorted { $0.1 > $1.1 }
    }
}

func axisCeiling(_ value: Double) -> Double {
    guard value > 0 else { return 1 }
    let unit = pow(10, floor(log10(value)))
    return ([1, 1.5, 2, 2.5, 3, 4, 5, 10].first { $0 * unit >= value } ?? 10) * unit
}
