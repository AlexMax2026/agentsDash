import Foundation

// The moment a view describes. Nothing is known about the time between `seen` and `now`.
struct LiveClock: Equatable {
    let now, seen: Int
    var stale: Bool { now - seen > 15_000 }

    // A running step keeps running between two reads, so the known edge follows the clock.
    static func reading(_ report: LiveReport, at now: Int, failing: Bool) -> Self {
        let live = report.seen == report.now && !failing && now - report.now < 60_000
        return Self(now: max(now, report.now), seen: live ? max(now, report.now) : report.seen)
    }

    static func paused(_ report: LiveReport) -> Self { Self(now: report.now, seen: report.seen) }
}

// What a session or subagent is doing, and whether it needs the user. The helper judges it at the
// moment of each report. See src/activity/reports/live/state.rs.
struct LaneState: Decodable, Equatable, Sendable {
    enum Group: String, CaseIterable, Decodable, Sendable { case needs, yours, working, quiet }
    enum Phase: String, Decodable, Sendable {
        case model, tool, agents, background, done, stalled, error, limit, question, approval
    }
    // Half, 95% and 99% of such steps took less than this in the past week.
    struct Usual: Decodable, Equatable, Sendable {
        let p50, p95, p99: Int

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            (p50, p95, p99) = try (row.decode(Int.self), row.decode(Int.self), row.decode(Int.self))
        }
    }
    struct Late: Decodable, Equatable, Sendable {
        let slow, stalled: Int

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            (slow, stalled) = try (row.decode(Int.self), row.decode(Int.self))
        }
    }

    var group: Group
    let phase: Phase
    var since: Int
    // Short enough for the narrowest column, next to a timer that counts hours.
    var label: String
    // What the step is about, in the words of the agent where it gave any.
    var summary: String
    var tool: String
    // The subagent this is about. Empty for the session itself.
    var subagent: String
    // Subagents or commands that still run.
    let count: Int
    // Attempt and limit of a request the API refused.
    let retry: [Int]?
    // The log says so itself. Otherwise a missing start row suggests it.
    let logged: Bool
    // The user marked it done, or a subagent that it would speak for.
    let marked: Bool
    let slow: Bool
    let usual: Usual?
    // Nil for a step that cannot be late.
    let late: Late?

    // The first 62% of a meter is the time that 95% of steps finish in. The rest leads up to stalled.
    static let notch = 0.62
    func meter(_ elapsed: Int) -> Double? {
        guard let usual, let late, usual.p95 > 0 else { return nil }
        let (elapsed, p95) = (Double(max(0, elapsed)), Double(usual.p95))
        if elapsed <= p95 { return Self.notch * elapsed / p95 }
        return min(1, Self.notch + (1 - Self.notch) * (elapsed - p95) / max(1, Double(late.stalled) - p95))
    }
}

extension LaneState.Group {
    var neutralLabel: String {
        switch self {
        case .working: "Working"
        case .needs: "Attention"
        case .yours: "Ready for input"
        case .quiet: "Quiet"
        }
    }
}

// Every listed session, grouped by what it needs from the user, in the order of the report.
struct LaneBoard {
    typealias Order = [LaneState.Group: [String]]

    var groups: [LaneState.Group: [LiveReport.Lane]]

    init(_ report: LiveReport) { groups = Dictionary(grouping: report.lanes, by: \.state.group) }

    subscript(group: LaneState.Group) -> [LiveReport.Lane] { groups[group] ?? [] }
    var order: Order { groups.mapValues { $0.map(\.id) } }

    // Rows keep their place while the pointer is over them. New sessions join at the end.
    func keeping(_ order: Order?) -> Self {
        guard let order else { return self }
        var board = self
        var left = Dictionary(uniqueKeysWithValues: groups.values.joined().map { ($0.id, $0) })
        for group in LaneState.Group.allCases {
            board.groups[group] = (order[group] ?? []).compactMap { left.removeValue(forKey: $0) }
        }
        for group in LaneState.Group.allCases {
            board.groups[group]?.append(contentsOf: self[group].filter { left[$0.id] != nil })
        }
        return board
    }
}
