import Foundation

// Only publish a snapshot after validating the selection and revision that requested it.
@MainActor
final class HistoryStore {
    var ranges = [HistorySnapshot]()
    var hourSnapshot, sessionSnapshot: HistorySnapshot?
    // Fallbacks are display-only. Queries and actions always use the matched snapshots below.
    var rangeSelection: Date?
    var rolling = [HistoryRange: HistorySnapshot]()
}

extension AppState {
    // Nil for a scope on the calendar, and until the first read of a rolling one ends.
    private var rollingReport: Report? {
        guard let window = breakdownScope.rolling, let snapshot = historyStore.rolling[window],
            snapshot.query == rollingQuery(window, at: captured) else { return nil }
        return snapshot.report
    }
    // The breakdown then keeps its layout without showing numbers of another period.
    var awaitingBreakdown: Bool { breakdownScope.rolling != nil && rollingReport == nil }
    var displayedRange: Report? { isArchive && !isGateway ? historyStore.ranges.first?.report : nil }
    var displayedBreakdown: Point? {
        let date = history == nil ? historyStore.rangeSelection ?? chosen : chosen
        return (rollingReport ?? displayedRange)?.breakdown(breakdownScope, on: date)
    }
    var displayedHours: Report? { isArchive && !isGateway ? historyStore.hourSnapshot?.report : nil }
    var displayedSessions: HistorySnapshot? {
        guard isArchive && !isGateway, let hourSnapshot = historyStore.hourSnapshot, let sessionSnapshot = historyStore.sessionSnapshot else { return nil }
        var scope = hourSnapshot.query
        scope.history = .sessions
        scope.offset = sessionSnapshot.query.offset
        scope.sessionOrder = sessionSnapshot.query.sessionOrder
        return sessionSnapshot.query == scope ? sessionSnapshot : nil
    }
    var showingPreviousHistory: Bool {
        if view.explored {
            return (displayedHours != nil && hours == nil) || (displayedSessions != nil && sessions == nil)
        }
        return displayedRange != nil && history == nil
    }
    // Whether the page has a report on screen, even that of an earlier selection.
    var showsReport: Bool {
        guard isArchive else { return page == .model ? data != nil : currentReport != nil }
        return (view.explored ? displayedHours : displayedRange) != nil
    }
    // The results on screen answer the current selection, even while a refresh is running.
    var showingCurrentHistory: Bool {
        guard isArchive else { return currentReport != nil }
        return view.explored ? hours != nil && sessions != nil : history != nil
    }
    var history: Report? {
        guard isArchive && !isGateway, let rangeSnapshot = historyStore.ranges.first,
            rangeSnapshot.matches(query, from: start, through: end) else { return nil }
        return rangeSnapshot.report
    }
    var selectedDay: Point? {
        history?.breakdown(.day, on: chosen)
    }
    var hours: Report? {
        guard isArchive && !isGateway, let hourSnapshot = historyStore.hourSnapshot,
            hourSnapshot.matches(query, from: chosen, through: chosen) else { return nil }
        return hourSnapshot.report
    }
    var sessions: Report? {
        guard isArchive && !isGateway, let sessionSnapshot = historyStore.sessionSnapshot, sessionSnapshot.query.offset == query.offset,
            sessionSnapshot.query.sessionOrder == view.sessionOrder,
            sessionSnapshot.matches(query, from: chosen, through: chosen) else { return nil }
        return sessionSnapshot.report
    }

    private func snapshot(_ q: Scope, previous: HistorySnapshot?) async throws -> HistorySnapshot {
        let result = try await reply(q, after: previous?.query == q ? previous?.report : nil)
        try Task.checkCancellation()
        return try HistorySnapshot(q, reply: result, previous: previous)
    }

    func loadHistory(at now: Date, key: Int) async throws {
        if isGateway {
            // The gateway has its own retention window and reads. Never gate them on an Activity report.
            await loadStatus(at: now, key: key)
            return
        }
        let q = makeQuery(now, calendar: !view.explored)
        if !view.explored {
            // Only the most recent validated range may be displayed. Older ones are
            // merge inputs after the helper verifies the exact query and revision.
            let previous = historyStore.ranges.first { $0.query == q }
            let result = try await snapshot(q, previous: previous)
            // Publish both together, so the breakdown never belongs to another refresh than the calendar.
            var moved = false
            if let window = breakdownScope.rolling {
                let recent = try await snapshot(rollingQuery(window, at: now), previous: historyStore.rolling[window])
                guard !Task.isCancelled, key == revision else { return }
                moved = historyStore.rolling[window]?.query != recent.query || !recent.report.draws(as: historyStore.rolling[window]?.report)
                historyStore.rolling[window] = recent
            }
            guard !Task.isCancelled, key == revision else { return }
            historyStore.ranges.removeAll { $0.query == q || !$0.canRetainRange }
            historyStore.ranges.insert(result, at: 0)
            historyStore.rangeSelection = chosen
            if historyStore.ranges.count > 4 { historyStore.ranges.removeLast() }
            publish(result.report, query: q, at: now, key: key, changed: moved)
            return
        }

        var page = q
        page.history = .sessions
        page.offset = query.offset
        page.sessionOrder = view.sessionOrder
        // Paging and sorting only affect sessions. A timer or manual reload refreshes both.
        let paging = lastQuery == q && historyStore.sessionSnapshot != nil && historyStore.sessionSnapshot?.query != page
        if !paging {
            let chart = try await snapshot(q, previous: historyStore.hourSnapshot)
            guard !Task.isCancelled, key == revision else { return }
            historyStore.hourSnapshot = chart
            publish(chart.report, query: q, at: now, key: key)
        }
        let rows = try await snapshot(page, previous: historyStore.sessionSnapshot)
        guard !Task.isCancelled, key == revision else { return }
        if rows.report.threadCount <= page.offset && page.offset > 0 {
            resetPage()
            return
        }
        publishSessions(rows, key: key)
    }
}
