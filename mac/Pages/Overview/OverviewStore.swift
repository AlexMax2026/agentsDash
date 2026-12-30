import Foundation

@MainActor
final class OverviewStore: ObservableObject {
    @Published private(set) var report: OverviewReport?
    @Published private(set) var issue: String?
    private(set) var scope: OverviewScope?
    private let bridge = Bridge()

    // Returns whether it read a new report. `keep` gets the answer and the computer that was
    // asked for, and refuses an answer about a computer that is gone.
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
        // The Overview picker applies to charts and models. Its session list covers all computers.
        detail = Trace(app: session.app, thread: session.thread, start: overview.scope?.days.first ?? 0)
    }
}
