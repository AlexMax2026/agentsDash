import Foundation

struct OverviewSeries: Hashable, Decodable, Sendable {
    let name: String
    let tone: SeriesTone

    private enum Key: String, CodingKey { case name, tone }

    // The helper names an app as the logs do, and sends no name for what they name no model or app for.
    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: Key.self)
        name = try agentName(values.decode(String.self, forKey: .name)).known
        tone = try values.decode(SeriesTone.self, forKey: .tone)
    }
}

// Tokens per minute over the last hour. Each point is the average of two minutes.
struct OverviewPace: Decodable, Sendable {
    struct Line: Decodable, Identifiable, Sendable {
        let series: OverviewSeries
        let values: [Double]
        let id: String
        var last: Double { values.last ?? 0 }

        private enum Key: String, CodingKey { case model, values }

        init(from decoder: Decoder) throws {
            series = try OverviewSeries(from: decoder)
            let data = try decoder.container(keyedBy: Key.self)
            id = try data.decode(String.self, forKey: .model)
            values = try data.decode([Double].self, forKey: .values)
        }
    }
    struct Peak: Decodable, Sendable {
        let point: Int
        let value: Double
        var label: String { compact(Int(value.rounded()), digits: 3) }
    }
    static let points = 60

    let start: Int
    // Largest first. A line that never leaves the baseline is left out.
    let lines: [Line]
    // The highest point of any line. Nil without usage.
    let peak: Peak?
    // Points after this one are unknown.
    let known: Int
    let totals: [Double]

    // When the two minutes behind a point ended.
    func time(_ point: Int) -> Int { start + (point + 2) * 60_000 }
    var now: Double? { known == Self.points ? totals.last : nil }
}

struct ClientLimits: Decodable, Sendable {
    // The main limits have the first two places, and all others share the third.
    let bars: [LimitBar?]
    let plan: String?
    // Why it has not answered since.
    let issue: String?
}

struct LimitBar: Decodable, Sendable {
    // Whether it lasts until the reset at the pace since it began.
    enum State: String, Decodable, Sendable { case enough, short, critical }
    struct Limit: Decodable, Sendable {
        // Empty when it covers every model.
        let models: String
        let minutes, time: Int
        // The share that is left.
        let left: Double
        // The share of the period before the reset. Nil when the app does not say when that is.
        let rest: Double?
        let resetsIn: Int?
        // Nil when it lasts until the reset.
        let emptyIn: Int?
        let state: State
        // The identifier of the computer that told it. Nil while only one is known.
        let computer: String?
        var origin: SessionOrigin?
        var asOf: Int?
    }
    // One word for its models. Nil for the main limits, which go by their length.
    let name: String?
    // The models that all these limits are for. Nil when they differ.
    let models: String?
    let limits: [Limit]
    // The one with the least left.
    let least: Int

    var shown: Limit { limits[least] }
    var title: String { name ?? limitPeriod(shown.minutes) }
}
