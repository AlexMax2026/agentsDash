import Foundation

@MainActor
final class LimitsStore: ObservableObject {
    @Published private(set) var report: LimitsReport?
    @Published private(set) var issue: String?
    // A link from Overview. Never stored with the user's view preferences.
    @Published var focusAccount: String?
    let reader = UsageReader()
    let zoom = TimelineZoom(page: .usage, limits: UsageTimeline.bounds)

    // Returns whether it read a new report.
    func load() async -> Bool {
        do {
            let next = try await reader.read()
            try Task.checkCancellation()
            report = next
            issue = nil
            return true
        } catch {
            if !Task.isCancelled { issue = error.localizedDescription }
            return false
        }
    }
}
