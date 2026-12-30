import Foundation

// One stacked bar per calendar week, clipped to the selected range.
struct UsageBars {
    let metric: BreakdownOrder.Column
    let weeks: [Range<Int>]
    let totals: [Double]
    let keys: [SeriesKey]
    let parts: [[Double]]
    let overall: [Double]
    private let chart: UsageChart

    var milestones: [UsageMilestone] { chart.milestones }

    init(_ chart: UsageChart, weeks: [Range<Int>], metric: BreakdownOrder.Column, byApp: Bool) {
        self.chart = chart
        self.weeks = weeks
        self.metric = metric
        totals = chart.totals.map(Double.init)
        keys = chart.series.map { SeriesKey($0.name, tone: $0.tone, family: $0.family, byApp: byApp) }
        parts = chart.totals.indices.map { bar in chart.series.map { Double($0.parts[bar]) } }
        overall = chart.series.map { Double($0.total) }
    }

    // The bar keeps its true total even when overlapping groups add up to more.
    func heights(_ bar: Int) -> [Double] {
        let sum = parts[bar].reduce(0, +)
        return sum > 0 ? parts[bar].map { $0 / sum * totals[bar] } : parts[bar]
    }

    func items(at bar: Int?) -> [KeyItem] {
        let amounts = bar.map { parts[$0] } ?? overall
        let sum = amounts.reduce(0, +)
        return keys.indices.map { i in
            let ratio = sum > 0 ? amounts[i] / sum : 0
            let share = ratio > 0 && ratio < 0.005 ? "<1%" : ratio.formatted(.percent.precision(.fractionLength(0)))
            let names = chart.series[i].members.map { agentName($0).known }
            var detail = names.prefix(12).joined(separator: "\n")
            if names.count > 12 { detail += "\n\(names.count - 12) more" }
            if chart.reading == .share {
                let unit = metric == .sessions ? "session" : "minute"
                detail += "\n\nOne \(unit) can use several models, so this shows a proportion instead of a count."
            }
            if bar.map({ chart.joined[$0].contains(i) }) ?? chart.series[i].joined {
                detail += "\n\n" + SharedUsage.note
            }
            return KeyItem(
                key: keys[i], amount: overall[i], value: chart.reading == .share ? share : metric.text(amounts[i]),
                share: chart.reading == .amountAndShare && ratio > 0 ? share : "", detail: detail)
        }
    }

    func tick(_ value: Double) -> String {
        if value == 0 { return "0" }
        return metric == .active && value.truncatingRemainder(dividingBy: 60) == 0
            ? number(Int(value / 60)) + "h" : metric.text(value)
    }
}
