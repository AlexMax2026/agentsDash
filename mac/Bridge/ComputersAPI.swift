struct SessionOrigin: Codable, Sendable, Equatable {
    let id, name: String
    let here: Bool
}

// A computer whose statistics a page can show. See Reach::describe in src/history/store/read/reach.rs.
struct Computer: Decodable, Identifiable, Equatable, Sendable {
    // The value of a request for this computer, whatever its identifier.
    static let this = "here"

    let id, name: String
    let here: Bool
    // When it last answered. Nil for this computer.
    let updated: Int?
    // "current", "behind" or "incomplete".
    let state: String
}
struct ComputersReply: Decodable, Sendable {
    let computers: [Computer]
    // Nil before the first history.
    var history: HistoryStatus?
}

// What Settings says about the history of each computer, in the words of the helper.
struct HistoryStatus: Decodable, Equatable, Sendable {
    struct Notice: Decodable, Equatable, Sendable {
        struct Action: Decodable, Equatable, Sendable { let id, label: String }
        let text: String
        var action: Action?
    }
    struct Entry: Decodable, Identifiable, Equatable, Sendable {
        let id, name: String
        let here, counted: Bool
        let text: String?
        let notices: [Notice]
    }
    let summary: String
    let computers: [Entry]
}
