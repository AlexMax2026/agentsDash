import Foundation

@MainActor
final class OverviewStore: ObservableObject {
    @Published private(set) var report: OverviewReport?
    @Published private(set) var issue: String?
    private(set) var scope: OverviewScope?
    private let bridge = Bridge()

    // Returns true on a new report. `keep` rejects replies for removed computers.
    func load(_ scope: OverviewScope, keep: (OverviewReport, String) -> Bool) async -> Bool {
        // The numbers of one computer never stand in for those of another.
        if let last = self.scope, last.computer != scope.computer { (self.scope, report) = (nil, nil) }
        do {
            let next = try await bridge.fetch(OverviewReport.self, ["overview", jsonArg(scope)])
            try Task.checkCancellation()
            guard keep(next, scope.computer) else { return false }
            self.scope = scope
            report = next
            issue = nil
            return true
        } catch {
            if !Task.isCancelled { issue = error.localizedDescription }
            return false
        }
    }
}

extension AppState {
    func open(_ session: OverviewReport.Session) {
        detail = Trace(app: session.app, thread: session.thread, start: overview.scope?.days.first ?? 0, computer: query.computer)
    }
}
