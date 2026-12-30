import Foundation

struct LiveSelection: Codable, Equatable {
    static let bounds = 1...(24 * 60)
    static let windows = [1, 2, 4, 8, 24].map { window($0 * 60) }
    var minutes = 4 * 60
    var priced = false
    private var savedOrder: MonitorOrder?
    var order: MonitorOrder {
        get { savedOrder ?? MonitorOrder() }
        set { savedOrder = newValue.field == .status ? nil : newValue }
    }

    static func label(_ minutes: Int) -> String {
        if minutes < 60 { return "\(minutes)m" }
        let hours = "\(minutes / 60)h"
        return minutes % 60 == 0 ? hours : "\(hours) \(minutes % 60)m"
    }

    static func window(_ minutes: Int) -> (minutes: Int, label: String, title: String) {
        let short = label(minutes)
        let period = switch minutes {
        case 1: "minute"
        case 2..<60: "\(minutes) minutes"
        case 60: "hour"
        default: minutes % 60 == 0 ? "\(minutes / 60) hours" : short
        }
        return (minutes, short, "Last " + period)
    }
}

struct LiveScope: Encodable, Equatable, Sendable {
    // Length of the time axis, and its width on the page in points.
    let minutes: Int
    let width: Double
    // The sessions whose rows are open. Nil for every row.
    let open: [String]?
    let prices = true
    // Without bars, the report only tells what each session does now and what all of them used.
    var bars = true
}

@MainActor
final class LiveStore: ObservableObject {
    @Published private(set) var report: LiveReport?
    @Published private(set) var issue: String?
    // False while the window is minimized or covered.
    @Published var visible = true
    @Published var opened: String?
    // How wide the time axis is on the page.
    var width: CGFloat = 0

    let zoom = TimelineZoom(page: .monitor, limits: LiveSelection.bounds)
    private let bridge = Bridge()
    private var loaded = Date.distantPast
    private var drawn: (scope: LiveScope, time: Date)?

    // An old report says nothing about now.
    func open() {
        if Date().timeIntervalSince(loaded) > 60 { report = nil }
        opened = nil
        issue = nil
    }

    func load(_ scope: LiveScope, host: HostConnection? = nil) async -> Bool {
        var request = scope
        request.bars = !holds(scope)
        do {
            var next = try await read(request, host: host)
            // The time axis shows what waits for the user too, so both change together.
            if !request.bars, next.waiting != report?.waiting || next.liveWords != report?.liveWords {
                request.bars = true
                next = try await read(request, host: host)
            }
            try Task.checkCancellation()
            loaded = Date()
            // First, because it also takes the only computer off the sessions, as in the report before.
            next.restrictRemoteWords(host?.state?.connection?.liveWords)
            if request.bars { drawn = (scope, loaded) } else if let report { next.keepBars(of: report) }
            issue = nil
            report = next
            return true
        } catch {
            if !Task.isCancelled { issue = error.localizedDescription }
            return false
        }
    }

    func hideRemoteWords() {
        guard report != nil else { return }
        report?.restrictRemoteWords(false)
        drawn = nil
    }

    private struct Reply: Decodable { let result: LiveReport }

    private func read(_ scope: LiveScope, host: HostConnection?) async throws -> LiveReport {
        if let host {
            let bytes = try await host.send("now", scope)
            var report = try JSONDecoder().decode(Reply.self, from: bytes).result
            report.useOwnClock()
            return report
        }
        return try await bridge.fetch(LiveReport.self, ["live", jsonArg(scope)])
    }

    // Reuse bars for at most one column on short timelines, and never longer than 15 seconds.
    private func holds(_ scope: LiveScope) -> Bool {
        guard let drawn, drawn.scope == scope, let report, report.time != nil else { return false }
        return Date().timeIntervalSince(drawn.time) < min(15, Double(scope.minutes))
            && report.lanes.allSatisfy { $0.remote || $0.timeline != nil }
    }
}

extension LiveReport {
    var sessionPeriod: String { "in the " + LiveSelection.window(minutes).title.lowercased() }

    var waiting: [String: LaneState] {
        let waiting = lanes.filter { $0.state.group == .needs || $0.state.group == .yours }
        return Dictionary(uniqueKeysWithValues: waiting.map { ($0.id, $0.state) })
    }

    mutating func keepBars(of last: LiveReport) {
        let previous = Dictionary(last.lanes.map { ($0.id, $0) }) { $1 }
        for i in lanes.indices {
            guard let old = previous[lanes[i].id], old.origin?.id == lanes[i].origin?.id else { continue }
            lanes[i].timeline = old.timeline
        }
        (time, usage) = (last.time, last.usage)
    }
}
