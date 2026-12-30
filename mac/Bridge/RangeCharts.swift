import Foundation

// The charts of a range of days as the helper sends them, by the rules in
// src/activity/reports/history/charts.rs. They hold every grouping and metric, so a choice reads nothing.
struct RangeCharts: Decodable, Sendable, Equatable {
    // The start of each bar in ms, then the end of the last one.
    let weeks: [Int]
    let active, streak: Int
    // What was reached by each day, for the sparklines of a cumulative view. The gateway sends none.
    let running: [String: [Int?]]?
    let apps, models: [String: MetricChart]

    var bars: [Range<Int>] { zip(weeks, weeks.dropFirst()).map { $0..<$1 } }
    // What it takes to keep, as rows of a point. A row holds some twenty numbers.
    var rows: Int {
        let numbers = (Array(apps.values) + Array(models.values)).reduce(0) { sum, chart in
            sum + chart.days.levels.count * 3
                + (chart.weekly.series + chart.cumulative.series).reduce(0) { $0 + $1.parts.count }
        }
        return numbers / 20
    }

    // Only for a metric that `answers` has found.
    func chart(byApp: Bool, _ metric: BreakdownOrder.Column) -> MetricChart {
        (byApp ? apps : models)[metric.chartKey]!
    }

    // Whether these are the charts of these days, with all lists in step.
    func answers(_ edges: [Int], _ metrics: [BreakdownOrder.Column]) -> Bool {
        let days = edges.count - 1
        guard days > 0, weeks == calendarWeekEdges(edges),
            running?.values.allSatisfy({ $0.count == days }) != false
        else { return false }
        return metrics.allSatisfy { metric in
            [apps, models].allSatisfy { group in
                guard let chart = group[metric.chartKey] else { return false }
                return chart.days.covers(days)
                    && chart.weekly.covers(weeks.count - 1) && chart.cumulative.covers(weeks.count - 1)
            }
        }
    }
}

struct MetricChart: Decodable, Sendable, Equatable {
    let days: DayChart
    let weekly, cumulative: UsageChart
}

// The calendar. Names are the apps or model IDs that lead a day, and lists refer to them by place.
struct DayChart: Decodable, Sendable, Equatable {
    // Days that one color leads, and those of each name behind it.
    struct Series: Decodable, Sendable, Equatable {
        let name: String
        let tone: SeriesTone
        let family: ModelFamily?
        let days: Int
        let versions: [[Int]]
    }
    let levels: [Int]
    let top: Int
    let names: [String]
    let leaders: [[Int]]
    // What each leader of a day has. A count of distinct models has none.
    let amounts: [Int?]
    let series: [Series]

    func covers(_ count: Int) -> Bool {
        [levels.count, leaders.count, amounts.count].allSatisfy { $0 == count }
            && leaders.allSatisfy { $0.allSatisfy(names.indices.contains) }
            && series.allSatisfy { $0.versions.allSatisfy { $0.count == 2 && names.indices.contains($0[0]) } }
    }
}

// The first day on which the running total reached a round step.
struct UsageMilestone: Decodable, Sendable, Equatable {
    let value: Double
    let time, bar, days: Int
}
struct UsageChart: Decodable, Sendable, Equatable {
    struct Series: Decodable, Sendable, Equatable {
        let name: String
        let tone: SeriesTone
        let family: ModelFamily?
        let members: [String]
        let total: Int
        // Whether a message counts for several of its models.
        let joined: Bool
        let parts: [Int]
    }
    // Groups can share a session or a minute, so some entries show proportions only.
    enum Reading: String, Decodable { case amountAndShare = "both", amount, share }
    let reading: Reading
    let totals: [Int]
    let series: [Series]
    // The places of the series with a shared message, per bar.
    let joined: [[Int]]
    let milestones: [UsageMilestone]

    func covers(_ bars: Int) -> Bool {
        totals.count == bars && joined.count == bars && series.allSatisfy { $0.parts.count == bars }
            && joined.allSatisfy { $0.allSatisfy(series.indices.contains) }
    }
}
