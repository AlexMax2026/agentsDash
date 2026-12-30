// How the helper names an event: a text that every computer has in common, or a number of the history here, which
// the gateway keeps.
// A question sends back what the answer had, so the helper knows which one is meant.
enum EventName: Hashable, Sendable, CustomStringConvertible, ExpressibleByIntegerLiteral {
    case number(Int)
    case key(String)

    // Zero is no event, and asks for the latest one.
    static let none = Self.number(0)

    init(integerLiteral value: Int) { self = .number(value) }

    var description: String {
        switch self {
        case .number(let id): String(id)
        case .key(let id): id
        }
    }
    // A line of the log that is no event of the index has a negative number.
    var isIndexed: Bool { self != .none && !description.hasPrefix("-") }
}

extension EventName: Codable {
    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer()
        if let id = try? value.decode(Int.self) { self = .number(id) } else { self = .key(try value.decode(String.self)) }
    }
    func encode(to encoder: Encoder) throws {
        var value = encoder.singleValueContainer()
        switch self {
        case .number(let id): try value.encode(id)
        case .key(let id): try value.encode(id)
        }
    }
}
