import Foundation

extension AppState {
    func loadLive() async -> Bool {
        // A view that stands still cannot ask for more later, so it has every row.
        let open = paused ? nil : live.opened.map { [$0] } ?? []
        let scope = LiveScope(minutes: view.live.minutes, width: live.width, open: open)
        guard await live.load(scope, host: host) else { return false }
        if view.live.priced { follow(live.report?.pricing) }
        return true
    }

    // The resident process counts at any time. Nil while nothing is known about now.
    var needs: Int? { host.state?.attention }

    // The resident process keeps the marks and judges by them, so the page asks for the result.
    func mark(_ lane: LiveReport.Lane, done: Bool) async {
        do {
            if done {
                try await host.send("done", DoneRequest(id: lane.id, since: lane.marked))
            } else {
                try await host.send("undone", UndoneRequest(id: lane.id))
            }
        } catch { return problem = error.localizedDescription }
        _ = await loadLive()
    }
}
