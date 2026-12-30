import Foundation

struct LiveTime: Decodable, Sendable {
    // How often sessions waited for you, and for how long.
    struct Waits: Decodable, Equatable, Sendable { let count, total, longest: Int }
    // How long nothing showed in half of the answers, and how many times the usual where that is
    // worth a word.
    struct Thought: Decodable, Sendable {
        let now: Int
        let above: Double?
    }
    enum Writing: String, Decodable, Sendable { case commands, replies, both }
    struct Program: Decodable, Sendable {
        let name: String
        let time: Int

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            (name, time) = try (row.decode(String.self), row.decode(Int.self))
        }
    }
    // What holds the sessions up.
    enum Verdict: Decodable, Sendable {
        // No session has a turn open.
        case nobody
        // So many sessions wait for you, the longest since then.
        case you(sessions: Int, since: Int)
        // No answer is complete yet.
        case answer
        // The kind that took most of the time, or two that took about as much.
        case kinds(kinds: [LiveReport.Share], usual: Int?)
    }

    // One column of the chart covers this many milliseconds.
    let step: Int
    // How many sessions waited for what in each column, on average. The columns are numbered by the clock.
    private let columns: [Int: WaitTime]
    // The highest column on each side.
    let peak: (server: Double, mac: Double)
    // Milliseconds by kind. An answer in progress only counts once it is complete.
    let spent: [Int]
    let sessions: Int
    let waits: Waits
    // The share of each kind in `Wait.known` over the past week.
    let usual: [Double]?
    let thought: Thought?
    let writing: Writing?
    // Changes to files.
    let changes: Int
    // What ran on this Mac, the longest first.
    let programs: [Program]
    let verdict: Verdict

    private enum Key: String, CodingKey {
        case step, columns, spent, sessions, waits, usual, thought, writing, changes, programs, verdict
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: Key.self)
        step = try values.decode(Int.self, forKey: .step)
        var rows = try values.nestedUnkeyedContainer(forKey: .columns)
        var columns = [Int: WaitTime](), peak = (server: 0.0, mac: 0.0)
        while !rows.isAtEnd {
            var row = try rows.nestedUnkeyedContainer()
            let start = try row.decode(Int.self), working = try WaitTime(thousandths: &row)
            columns[start / step] = working
            peak = (max(peak.server, working.server), max(peak.mac, working[.run]))
        }
        (self.columns, self.peak) = (columns, peak)
        spent = try values.decode([Int].self, forKey: .spent)
        sessions = try values.decode(Int.self, forKey: .sessions)
        waits = try values.decode(Waits.self, forKey: .waits)
        usual = try values.decodeIfPresent([Double].self, forKey: .usual)
        thought = try values.decodeIfPresent(Thought.self, forKey: .thought)
        writing = try values.decodeIfPresent(Writing.self, forKey: .writing)
        changes = try values.decode(Int.self, forKey: .changes)
        programs = try values.decode([Program].self, forKey: .programs)
        verdict = try values.decode(Verdict.self, forKey: .verdict)
    }

    func working(at time: Int) -> WaitTime { columns[time / step] ?? .zero }

    var worked: Int { LiveReport.Wait.known.reduce(0) { $0 + spent[$1.rawValue] } }
    var shares: [Double]? {
        worked > 0 ? LiveReport.Wait.known.map { Double(spent[$0.rawValue]) / Double(worked) } : nil
    }
}

// Whole percentages that add up to 100.
func percentages(_ parts: [Double]) -> [Int] {
    let sum = parts.reduce(0, +)
    guard sum > 0 else { return parts.map { _ in 0 } }
    let exact = parts.map { $0 / sum * 100 }
    var whole = exact.map { Int($0) }
    let missing = 100 - whole.reduce(0, +)
    let order = exact.indices.sorted { exact[$0] - exact[$0].rounded(.down) > exact[$1] - exact[$1].rounded(.down) }
    for i in order.prefix(missing) { whole[i] += 1 }
    return whole
}
