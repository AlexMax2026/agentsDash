import Foundation

enum BreakdownScope: String {
    case range = "Full range"
    case lastWeek = "Last 7 days"
    case lastDay = "Last 24h"
    // Picked on the calendar or on a bar.
    case week, day

    static let tabs = [range, lastWeek, lastDay]

    // Set when the scope ends now. It is then a report of its own, whatever dates the calendar shows.
    var rolling: HistoryRange? {
        switch self {
        case .lastWeek: .week
        case .lastDay: .day
        case .range, .week, .day: nil
        }
    }
}

// Keep one complete reply per scope. A revision is valid only with that exact query,
// including boundaries, dimension filters, computer, search and (for sessions) page offset.
struct HistorySnapshot {
    let query: Scope
    let report: Report

    // Keep high-cardinality or unversioned ranges only while displayed.
    var canRetainRange: Bool {
        guard report.revision != nil, query.search.isEmpty else { return false }
        var rows = report.apps.count + report.models.count + (report.charts?.rows ?? 0)
        for series in [report.points, report.weeklyPoints ?? []] {
            for point in series {
                rows += point.apps.count + point.models.count
                if rows > 16_384 { return false }
            }
        }
        return true
    }

    func matches(_ filters: Scope, from: Date, through: Date) -> Bool {
        query.edges.first == from.ms && query.edges.last == through.days(1).ms
            && query.app == filters.app && query.project == filters.project
            && query.model == filters.model && query.search == filters.search
            && query.computer == filters.computer
    }

    init(_ query: Scope, reply: ReportReply, previous: HistorySnapshot?) throws {
        self.query = query
        let invalid = Bridge.Failure(message: "Incomplete History data. Refresh the local index.")
        switch reply {
        case .unchanged(let fresh):
            guard let previous, previous.query == query, previous.report.revision == fresh.revision
            else { throw invalid }
            report = previous.report.renewed(by: fresh)
        case .full(let reply):
            var next = reply
            if reply.incremental == true {
                guard let previous, previous.query == query, previous.report.revision != nil,
                    query.history == .range
                else { throw invalid }
                let old = previous.report
                func merge<T: Identifiable>(_ points: [T], _ changes: [T]) throws -> [T] where T.ID == Int {
                    if changes.isEmpty { return points }
                    var replacements = [Int: T]()
                    for point in changes {
                        guard replacements.updateValue(point, forKey: point.id) == nil else { throw invalid }
                    }
                    let result = points.map { replacements.removeValue(forKey: $0.id) ?? $0 }
                    guard replacements.isEmpty else { throw invalid }
                    return result
                }
                next.points = try merge(old.points, reply.points)
                next.weeklyPoints = try merge(old.weeklyPoints ?? [], reply.weeklyPoints ?? [])
            }
            func validate(_ points: [Point]?, edges: [Int]) throws {
                guard let points, edges.count > 1, points.count == edges.count - 1 else { throw invalid }
                for (i, point) in points.enumerated() {
                    guard point.start == edges[i], point.end == edges[i + 1] else { throw invalid }
                }
            }
            switch query.history {
            case .range:
                guard let charts = next.charts, charts.answers(query.edges, BreakdownOrder.Column.measured),
                    charts.running != nil
                else { throw invalid }
                try validate(next.points, edges: query.edges)
                try validate(next.weeklyPoints, edges: charts.weeks)
            case .hours, .recent:
                try validate(next.points, edges: query.edges)
            case .sessions:
                guard next.groups.count <= 60, next.groups.allSatisfy({ $0.fits(next.threads.count) }) else {
                    throw invalid
                }
            case .models, nil: throw invalid
            }
            report = next
        }
    }
}

extension Report {
    func breakdown(_ scope: BreakdownScope, on date: Date) -> Point? {
        let instant = date.ms
        switch scope {
        case .range, .lastWeek, .lastDay:
            guard let first = points.first, let last = points.last else { return nil }
            return Point(start: first.start, end: last.end, stats: total, apps: apps, models: models, shared: shared)
        case .week:
            return weeklyPoints?.first { $0.start <= instant && instant < $0.end }
        case .day:
            return points.first { $0.start == instant }
        }
    }

    func calendar(period: String) -> Report {
        var result = self
        if period == "Weekly", let weeklyPoints { result.points = weeklyPoints }
        return result
    }
}
