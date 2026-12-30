import Foundation

// Which rows of a report are a session and its subagents, by their places, as the helper groups them.
struct SessionGroupPlaces: Decodable, Sendable, Equatable {
    let root: Int
    let subagents: [Int]
    // How many of the subagents are in these states.
    let running, attention: Int
    // The session with all its subagents. Missing in reports from before families.
    var stats: Stats?

    func fits(_ rows: Int) -> Bool { ([root] + subagents).allSatisfy { (0..<rows).contains($0) } }
}
