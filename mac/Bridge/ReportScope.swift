// The helper provides coverage text only for combined history. See src/activity/reports/coverage.rs.
struct ReportScope: Decodable, Sendable, Equatable {
    struct Note: Decodable, Sendable, Equatable {
        // Damage above the page, a warning beside the totals or a remark above the list. The footer has the others.
        enum Place: String, Decodable, Sendable { case page, total, list, footer }
        let text: String
        let place: Place
        let settings: String?
        let computer: String
    }
    let computers: [SessionOrigin]
    let until: Int?
    let state: String
    let label: String
    // Lines, of which the first repeats the label.
    let tip: String
    let notes: [Note]
    var unknown: Bool?

    var isBehind: Bool { state == "behind" }
    func notes(_ place: Note.Place) -> [Note] { notes.filter { $0.place == place } }
}
