import Foundation

// One scale for every account. The menu describes the entire axis, including the time after Now.
struct UsageTimeline {
    static let bounds = 30...(11 * 1440)
    static let windows = [60, 120, 240, 480, 1440, 4320, 10080, bounds.upperBound].map(window)

    static func window(_ value: Int) -> (minutes: Int, label: String, title: String) {
        if value > 1440 {
            let days = "\(value / 1440)d", remainder = value % 1440
            if remainder == 0 { return (value, days, "\(value / 1440) days") }
            let label = days + " " + window(remainder).label
            return (value, label, label)
        }
        if value % 60 != 0 { return (value, minutes(value), minutes(value)) }
        return (value, "\(value / 60)h", value == 60 ? "1 hour" : "\(value / 60) hours")
    }

    let start, now, end: Int
    let title: String
    let tick, bar: Int
    let ticks, bars: [Int]

    init(_ report: LimitsReport, minutes: Int) {
        // Scale both sides of the reader's full window by the same factor.
        now = report.now
        let span = minutes * 60_000
        let future = span * (report.end - now) / (report.end - report.start)
        end = now + future
        start = end - span
        title = Self.window(minutes).title
        tick = [15, 30, 60, 120, 180, 360, 720].first { $0 * 8 >= minutes } ?? 1440
        bar = minutes <= 1440 ? 15 : minutes <= 4320 ? 60 : 180
        ticks = Self.edges(start, end, step: tick)
        bars = Self.edges(start, now, step: bar)
    }

    // The selected amount must cover the same bars the highlight touches.
    func selection(_ a: Int, _ b: Int) -> ClosedRange<Int> {
        let low = min(a, b), high = max(a, b)
        guard let first = bars.last(where: { $0 <= low }),
              let last = bars.first(where: { $0 >= high }) else { return low...high }
        return first...last
    }

    var barPeriod: String { bar == 15 ? "15 min" : bar == 60 ? "hour" : "3 hours" }

    func resetTitle(_ time: Int) -> String {
        time > end ? "Resets " + shortDay(Date(ms: time)) + " →" : "Resets"
    }

    // Align to local midnight, including on days with a clock change.
    private static func edges(_ start: Int, _ end: Int, step: Int) -> [Int] {
        let days = boundaries(Date(ms: start).midnight, Date(ms: end))
        if step == 1440 { return [start] + days.dropFirst() }
        let length = step * 60_000
        var edges = [start]
        for (midnight, next) in zip(days, days.dropFirst()) {
            let first = midnight + (max(0, start - midnight) / length + 1) * length
            edges.append(contentsOf: stride(from: first, to: next, by: length))
            edges.append(next)
        }
        return edges
    }
}
