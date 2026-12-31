import Foundation

struct SessionGroupPlaces: Decodable, Sendable, Equatable {
    let root: Int
    let subagents: [Int]
    let running, attention: Int
    // The session with all its subagents. Missing in reports from before families.
    var stats: Stats?

    func fits(_ rows: Int) -> Bool { ([root] + subagents).allSatisfy { (0..<rows).contains($0) } }
}
