import Foundation

// USD per million tokens. Without a cache price, the list has none.
struct TokenRates: Codable, Equatable, Sendable {
    let input, output: Double
    let read, write: Double?
    // For what stays in the cache for an hour. Without it, all writes cost the same.
    var write1h: Double?
}

struct ModelPrice: Decodable, Equatable, Sendable {
    let standard: TokenRates
    // The input tokens above which a response costs more.
    let above: Int?
    // Where and when the user set it. Only from the one history of all computers.
    var origin: SessionOrigin?
    var asOf: Int?
}

// One effort of a model. The helper lists them from low to high, and an unreported effort last.
struct EffortShare: Decodable, Identifiable, Sendable, Equatable {
    let level: String
    let stats: Stats
    let share: Double
    // Shade 0 is the empty chart color. Real levels use the six shades of the model's hue.
    let shade: Int
    var id: String { level }

    private enum CodingKeys: String, CodingKey {
        case level = "name"
        case stats, share, shade
    }
}
