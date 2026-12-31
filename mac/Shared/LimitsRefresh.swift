import Foundation

// Overview and Usage share an in-flight refresh, including when switching pages.
@MainActor
final class LimitsRefresh {
    private var asked = Date.distantPast
    private var asking: Task<Void, Never>?

    // Debounce focus changes and recheck installations on return. The helper caches fresh answers between
    // five-minute refreshes.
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
