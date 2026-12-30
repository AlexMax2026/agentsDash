import Foundation

struct ModelOrder: Codable, Equatable {
    enum Column: String, Codable {
        case model = "Model"
        case firstSeen = "First seen"
        case tokens = "Tokens"
        case cost = "Cost"
        case cached = "Cached"

        func value(_ model: ModelUsage) -> Double? {
            switch self {
            case .model: nil
            case .firstSeen: model.firstSeen.map(Double.init)
            case .tokens: model.stats.tokens.map(Double.init)
            case .cost: model.stats.cost
            case .cached: model.stats.cachedShare
            }
        }
    }
    var column = Column.tokens
    var ascending = false

    func selecting(_ next: Column) -> Self {
        next == column
            ? Self(column: next, ascending: !ascending) : Self(column: next, ascending: next == .model)
    }

    // Ties keep the family order. Missing measurements stay last in either direction.
    func sorted(_ models: [ModelUsage]) -> [ModelUsage] {
        let family = models.map { (tone: SeriesTone.model($0.name), model: $0) }.sorted {
            SeriesTone.inFamilyOrder(($0.tone, $0.model.name), ($1.tone, $1.model.name))
        }.map(\.model)
        guard column != .model else { return ascending ? family : family.reversed() }
        let measured = family.compactMap { model in column.value(model).map { (model: model, value: $0) } }
        return measured.sorted { ascending ? $0.value < $1.value : $0.value > $1.value }.map(\.model)
            + family.filter { column.value($0) == nil }
    }
}

// Persisted across relaunches.
struct ModelSelection: Codable, Equatable {
    static let limit = 3
    // Nil for dates that no preset names.
    var range: HistoryRange? = .month
    var order = ModelOrder()
    // Oldest choice first. One shows details, several are compared, and none closes the panel.
    var picked = [String]() { didSet { unitemized = nil } }
    private var unitemized: Bool?
    // The panel shows what Claude Code did not itemize, instead of a model.
    var showsUnitemized: Bool {
        get { unitemized == true }
        set {
            picked = []
            unitemized = newValue ? true : nil
        }
    }

    // A filter or range can leave out a selected model. It returns with its rows.
    func shown(in models: [ModelUsage]) -> [ModelUsage] {
        picked.compactMap { name in models.first { $0.name == name } }
    }

    // A second click on the only selected row closes its details.
    mutating func show(_ name: String, in models: [ModelUsage]) {
        picked = shown(in: models).map(\.name) == [name] ? [] : [name]
    }

    // At the limit, a new choice replaces the oldest one.
    mutating func toggle(_ name: String, in models: [ModelUsage]) {
        var names = shown(in: models).map(\.name)
        if names.contains(name) {
            names.removeAll { $0 == name }
        } else {
            names.append(name)
        }
        picked = names.suffix(Self.limit)
    }
}

extension ModelUsage {
    // Whether the responses that report both IDs have the same one twice.
    enum Identity: String, Decodable, Sendable {
        case same, different, unconfirmed
        var title: String {
            switch self {
            case .same: "Same ID"
            case .different: "Different IDs"
            case .unconfirmed: "Unconfirmed"
            }
        }
    }

    var firstSeenDate: String { firstSeen.map(briefDay) ?? "—" }

    var logs: String { ListFormatter.localizedString(byJoining: apps.map(agentName)) + " logs" }

    var identityNote: String {
        let count = countLabel(stats.responses, "response")
        switch identity {
        case .unconfirmed: return logs + " do not record both the requested and the returned ID."
        case .same: return "\(number(ids.reduce(0) { $0 + $1.responses })) of \(count) report both IDs."
        case .different:
            return ids.map { "\($0.requested) → \($0.returned) · \(countLabel($0.responses, "response"))" }
                .joined(separator: "\n")
        }
    }

    func matches(_ term: String) -> Bool {
        let term = term.trimmingCharacters(in: .whitespacesAndNewlines)
        return term.isEmpty || name.localizedCaseInsensitiveContains(term)
            || ModelFamily.shortName(name).localizedCaseInsensitiveContains(term)
    }
}

extension SeriesLabel {
    static var unitemized: Self { Self(text: "Not itemized", logo: ModelFamily.claude.logo) }
}

extension Unitemized {
    var total: Int { tokens.read + tokens.write + tokens.output + tokens.new }
    var cachedShare: Double? {
        let input = tokens.read + tokens.write + tokens.new
        return input > 0 ? Double(tokens.read) / Double(input) : nil
    }
    // Of everything that Claude Code cost.
    var costShare: Double? { usd.flatMap { $0 > 0 ? $0 / ($0 + itemized) : nil } }
    var costCoverage: String {
        let open = models.filter { $0.usd == nil }.reduce(0) { $0 + $1.tokens }
        guard usd != nil else { return "No price for these models." }
        return open > 0 ? "\(costNote) Left out: \(compact(open, digits: 3)) tokens of models without a price." : costNote
    }
}

extension EffortShare {
    var label: String { level.isEmpty ? "Not reported" : level }

    static func leading(_ parts: [Self]) -> String {
        guard let top = parts.max(by: { $0.share < $1.share }) else { return "—" }
        return top.level.isEmpty ? top.label : top.label + " " + top.share.formatted(.percent.precision(.fractionLength(0)))
    }
}

// One bar per interval up to a month. Longer ranges put one week in a bar, or four after 14 months.
struct UsagePeriods: Equatable {
    // Nominal intervals per bar. Calendar weeks can be clipped at either end.
    let step: Int
    let bars: [Range<Int>]
    private let hourly: Bool

    static func step(for edges: [Int]) -> Int {
        let count = edges.count - 1
        return count <= 31 ? 1 : count <= 420 ? 7 : 28
    }

    init(edges: [Int]) {
        let count = max(0, edges.count - 1)
        let step = Self.step(for: edges)
        self.step = step
        if step == 7 {
            let weeks = calendarWeekEdges(edges)
            bars = zip(weeks, weeks.dropFirst()).map { $0..<$1 }
        } else {
            bars = stride(from: 0, to: count, by: step).map { edges[$0]..<edges[min($0 + step, count)] }
        }
        // The shortest day has 23 hours.
        hourly = bars.first.map { $0.count < 23 * 3_600_000 } ?? false
    }

    var title: String { (hourly ? "Hourly" : step == 1 ? "Daily" : step == 7 ? "Weekly" : "4-week") + " tokens" }

    func label(_ index: Int) -> String {
        let first = Date(ms: bars[index].lowerBound), last = Date(ms: bars[index].upperBound - 1)
        if hourly { return first.formatted(.dateTime.weekday(.abbreviated).hour()) }
        if step == 1 { return first.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day()) }
        return step == 7 ? shortDay(first) + " – " + shortDay(last) : historyDate(first) + " – " + historyDate(last)
    }

    func peak(_ values: [Int?]) -> String? {
        guard let top = values.indices.filter({ (values[$0] ?? 0) > 0 }).max(by: { values[$0]! < values[$1]! })
        else { return nil }
        return label(top) + ", " + compact(values[top], digits: 3)
    }

    // Labels below the title, as fractions of the width. Short ranges name both ends and longer ones the
    // months, thinned until each label has room.
    func ticks(fitting width: Double, room: Double = 30) -> [(position: Double, text: String)] {
        guard let first = bars.first?.lowerBound, let last = bars.last?.upperBound, width > 0 else { return [] }
        let start = Date(ms: first)
        guard step > 1 else {
            return [(0, hourly ? start.formatted(.dateTime.hour()) : shortDay(start)), (1, hourly ? "Now" : "Today")]
        }
        let calendar = Calendar.current
        let origin = step == 7 ? start.days(-start.daysSinceMonday).ms : first
        let length = Double(bars.count * step) * 86_400_000
        var starts = [Date]()
        var month = calendar.dateInterval(of: .month, for: start)!.start
        while month.ms < last {
            if month.ms >= first { starts.append(month) }
            month = calendar.date(byAdding: .month, value: 1, to: month)!
        }
        let space = width * 28 * 86_400_000 / length
        let step = [1, 2, 3, 4, 6, 12, 24].first { Double($0) * space >= room } ?? 24
        return starts.compactMap { start in
            let parts = calendar.dateComponents([.year, .month], from: start)
            let position = Double(start.ms - origin) / length
            guard (parts.year! * 12 + parts.month! - 1).isMultiple(of: step), position * width + room <= width
            else { return nil }
            let year = parts.month == 1 && starts.count > 12
            return (position, start.formatted(year ? .dateTime.year() : .dateTime.month(.abbreviated)))
        }
    }
}
