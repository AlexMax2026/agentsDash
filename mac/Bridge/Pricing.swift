struct Pricing: Decodable, Equatable, Sendable {
    let stale: [String]
    // The models that used tokens but have no price, with the time of their last use.
    let unpriced: [String: Int]
}
