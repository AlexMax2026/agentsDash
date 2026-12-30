import SwiftUI

struct BreakdownOrder: Hashable, Codable {
    enum Column: String, Codable {
        case name
        case content = "Bytes"
        case tokens = "Tokens"
        case active = "Active time"
        case sessions = "Sessions"
        case models = "Models used"

        static let measured = [content, tokens, active, sessions, models]
        var chartKey: String {
            switch self {
            case .name: ""
            case .content: "bytes"
            case .tokens: "tokens"
            case .active: "minutes"
            case .sessions: "sessions"
            case .models: "models"
            }
        }

        func value(_ stats: Stats) -> Int? {
            switch self {
            case .name: nil
            case .content: stats.bytes
            case .tokens: stats.tokens
            case .active: stats.minutes
            case .sessions: stats.threads
            case .models: stats.models
            }
        }
        func text(_ value: Double) -> String {
            switch self {
            case .content: shortBytes(Int(value))
            case .active: minutes(Int(value))
            case .tokens: compact(Int(value))
            default: number(Int(value))
            }
        }
    }
    let column: Column
    let ascending: Bool

    init(_ column: Column, ascending: Bool? = nil) {
        self.column = column
        self.ascending = ascending ?? (column == .name)
    }
    func selecting(_ next: Column) -> Self {
        next == column ? Self(next, ascending: !ascending) : Self(next)
    }
    func precedes(_ a: Breakdown, _ b: Breakdown) -> Bool {
        // Missing measurements stay last in either direction. Compare raw units before formatting.
        if column != .name {
            let x = column.value(a.stats)
            let y = column.value(b.stats)
            if let x, let y, x != y { return ascending ? x < y : x > y }
            if (x == nil) != (y == nil) { return x != nil }
        }
        if a.name.isEmpty != b.name.isEmpty { return !a.name.isEmpty }
        let result = a.name.localizedStandardCompare(b.name)
        if result == .orderedSame { return a.name < b.name }
        return result == (column == .name && !ascending ? .orderedDescending : .orderedAscending)
    }
}
