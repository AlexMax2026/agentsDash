import Foundation

// Usage in the time shown, in tokens or in estimated dollars, as the helper added it up.
struct LiveUsage {
    struct Model {
        let name: String
        let tone: SeriesTone
        let total: Double
    }
    struct Column {
        let start: Int
        let total: Double
        // In the order of the stack, from the bottom.
        let parts: [(model: Model, value: Double)]
    }

    let priced: Bool
    // The time shown, in words.
    let length: String
    let total: Double
    let unpriced: Int
    let usual: LiveReport.Usage.Level?
    let largest: Double
    let columns: [Column]
    // One column covers this many milliseconds.
    let step: Int
    let models: [Model]
    let top: Double

    // Nil for a report without the unit, which one for the page never is.
    init?(_ report: LiveReport, priced: Bool) {
        guard let usage = report.usage, let sums = priced ? usage.cost : usage.tokens else { return nil }
        self.priced = priced
        let minutes = report.minutes
        length = minutes < 60 ? "\(minutes) min"
            : minutes % 60 == 0 ? "\(minutes / 60) h" : LiveSelection.label(minutes)
        (total, unpriced, usual, largest) = (sums.total, sums.unpriced, sums.usual, sums.largest)
        let models = sums.models.map { Model(name: $0.name, tone: SeriesTone(rawValue: $0.tone)!, total: $0.total) }
        columns = sums.columns.map { bar in
            Column(start: bar.start, total: bar.total, parts: bar.parts.map { (models[$0.model], $0.value) })
        }
        (step, self.models, top) = (usage.step, models, sums.top)
    }

    // What a session has used since it started.
    func total(of lane: LiveReport.Lane) -> Double {
        lane.usageValue(priced: priced) ?? 0
    }
    func text(_ value: Double) -> String { priced ? dollars(value) : compact(Int(value), digits: 3) }

    // The panel labels the selected period separately.
    var comparison: String {
        guard total > 0 else { return unpriced > 0 ? "No list price for these models" : "" }
        guard let usual else { return "" }
        let ratio = total / usual.total
        if ratio >= 1.5 { return times(ratio) + " median" }
        return ratio <= 0.6 ? "Median " + text(usual.total) : "Near median"
    }

    // The models that used the most, in the fixed order.
    func leading(_ count: Int) -> [Model] {
        let most = models.sorted { $0.total > $1.total }.prefix(count).map(\.name)
        return models.filter { most.contains($0.name) }
    }

    func column(at time: Int) -> Column? { columns.last { $0.start <= time && time < $0.start + step } }
}

func times(_ ratio: Double) -> String { ratio.formatted(.number.precision(.fractionLength(ratio < 10 ? 1 : 0))) + "×" }
