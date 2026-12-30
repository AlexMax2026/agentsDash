import Foundation

extension AppState {
    // Chart one session over its own active span. The page filters and search still apply,
    // so the chart adds up to the totals in the session list. A session with subagents counts them too.
    func sessionQuery(_ row: SessionRow, family: SessionGroup? = nil) -> Scope? {
        let whole = family?.root.id == row.id ? family : nil
        guard var q = lastQuery, let first = whole?.first ?? row.stats.first, let last = whole?.last ?? row.stats.last
        else { return nil }
        guard let from = q.edges.first, let until = q.edges.last else { return nil }
        q.app = row.app
        q.thread = row.thread
        q.prices = true
        q.sessionDetail = true
        q.family = whole == nil ? nil : true
        q.state = ""
        q.sessionOrder = nil
        q.offset = 0
        q.context = nil
        q.edges = moments(first, last, from: from, until: until)
        return q
    }

    // Keep the first and last peaks off the edges and give a single event ten seconds of axis.
    // The chart never leaves the selected range.
    private func moments(_ first: Int, _ last: Int, from: Int, until: Int) -> [Int] {
        let margin = (last - first) / 50
        let end = min(max(last + 1 + margin, first + 10_000), until)
        let start = max(from, min(first - margin, end - 10_000))
        let span = end - start
        let count = min(180, max(1, span / 1000))
        return (0...count).map { start + span * $0 / count }
    }

    // Same boundaries as Overview and Model. Seven days are stored days, but 24 hours start inside one.
    func rollingQuery(_ window: HistoryRange, at now: Date) -> Scope {
        var q = makeQuery(now, calendar: window != .day)
        if window == .day { q.history = .recent }
        q.edges = window.edges(at: now)
        return q
    }

    func makeQuery(_ now: Date, calendar: Bool = false) -> Scope {
        if page == .model {
            let edges = range == .day ? HistoryRange.day.edges(at: now) : boundaries(start, end.days(1))
            let step = UsagePeriods.step(for: edges)
            return Scope(prices: true, app: query.app, project: query.project, computer: query.computer,
                         history: .models, edges: edges, bar: step == 7 ? 0 : step, calendarWeeks: step == 7)
        }
        var q = query
        if page == .request { q.sessionOrder = view.sessionOrder } else { q.state = "" }
        if isArchive || back == .history {
            q.content = ""
            q.direction = ""
            q.window = ""
        }
        if calendar {
            q.calendar = true
            q.history = .range
            q.charts = true
            q.offset = 0
            q.edges = boundaries(start, end.days(1))
        } else if let span {
            q.edges = [span.start, span.end]
            q.context = chartRange
        } else if isArchive || back == .history {
            q.edges = boundaries(chosen, chosen.days(1), hours: true)
            if isArchive { q.history = .hours; q.offset = 0 }
        } else {
            let range = minutes
            let last = now.ms + 1
            if range == 0 {
                q.edges = [0, last]
            } else {
                let duration = range * 60_000
                let pointCount = 180
                let width = duration / pointCount
                let first = last - duration
                // Only the two outside edges follow the refresh clock.
                let next = first - first % width + width
                q.edges = [first] + Array(stride(from: next, to: last, by: width)) + [last]
            }
        }
        // The split of a session into its main agent and subagents gives each part its cost.
        if page == .request && q.history == nil { q.prices = true }
        return q
    }
}
