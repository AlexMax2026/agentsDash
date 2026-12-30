// Up to when the numbers of an answer are complete. The helper writes every text of it, and only for the one history
// of all computers. See src/activity/reports/coverage.rs.
struct ReportScope: Decodable, Sendable, Equatable {
    struct Note: Decodable, Sendable, Equatable {
        // Damage above the page, a warning beside the totals or a remark above the list. The footer has the others.
        enum Place: String, Decodable, Sendable { case page, total, list, footer }
        let text: String
        let place: Place
        // The section of Settings that says more.
        let settings: String?
        let computer: String
    }
    // Those that count.
    let computers: [SessionOrigin]
    let until: Int?
    let state: String
    let label: String
    // Lines, of which the first repeats the label.
    let tip: String
    let notes: [Note]
    // The computer that was asked for is not known.
    var unknown: Bool?

    var isBehind: Bool { state == "behind" }
    func notes(_ place: Note.Place) -> [Note] { notes.filter { $0.place == place } }
}
