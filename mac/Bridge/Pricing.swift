// What an answer with dollars says about its prices.
struct Pricing: Decodable, Equatable, Sendable {
    // The price lists that are due.
    let stale: [String]
    // The models that used tokens but have no price, with the time of their last use.
    let unpriced: [String: Int]
}
