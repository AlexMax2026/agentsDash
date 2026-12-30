import Foundation

// Overview and Usage share an in-flight refresh, including when switching pages.
@MainActor
final class LimitsRefresh {
    private var asked = Date.distantPast
    private var asking: Task<Void, Never>?

    // Recheck installations when returning to the page. The helper reuses fresh answers without
    // launching the clients. Debounce rapid focus changes, then use the normal five-minute cadence.
    func keepCurrent(_ host: HostConnection, _ refresh: () -> Void) async {
        var interval: TimeInterval = 2
        while !Task.isCancelled {
            let wait = asked.addingTimeInterval(interval).timeIntervalSinceNow
            if wait > 0 {
                try? await Task.sleep(for: .seconds(wait))
                continue
            }
            // A client may be renewing its sign-in, so let it finish after the page is gone.
            let task = asking ?? Task {
                defer { (asked, asking) = (Date(), nil) }
                _ = try? await host.send("ask-limits")
            }
            asking = task
            await task.value
            interval = 300
            if !Task.isCancelled { refresh() }
        }
    }
}
