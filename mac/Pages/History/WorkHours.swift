import Foundation

struct WorkScope: Encodable, Hashable, Sendable {
    var app = "", project = "", model = "", search = ""
    var computer = ""
}

// The messages the user sent, by weekday and hour of the clock on this Mac, as the helper counts them.
struct WorkHours: Decodable, Equatable, Sendable {
    static let columns = 24
    struct Cell: Decodable, Equatable, Sendable {
        let messages, days: Int

        init(messages: Int, days: Int) { (self.messages, self.days) = (messages, days) }

        init(from decoder: Decoder) throws {
            var pair = try decoder.unkeyedContainer()
            messages = try pair.decode(Int.self)
            days = try pair.decode(Int.self)
        }
    }

    // Seven days of 24 hours, from Monday.
    let cells: [Cell]
    // The shade of each hour, and the count from which an hour has the last one.
    let levels: [Int]
    let top, total: Int
    // Nil without any message.
    let peak, busiestDay: Int?
    private let first: Int?

    var since: Date? { first.map { Date(ms: $0) } }

    private enum CodingKeys: String, CodingKey {
        case cells, levels, top, total, peak, busiestDay = "day", first = "since"
    }

    static func name(_ i: Int) -> String { WeekGrid.days[i / columns] + " " + clock(i % columns) }
    static func clock(_ hour: Int) -> String { String(format: "%02d:00", hour) }
}

@MainActor
final class WorkHoursStore: ObservableObject {
    @Published private var latest: (scope: WorkScope, hours: WorkHours)?
    @Published private(set) var failed = false
    private let bridge = Bridge()

    // Another filter's hours never stand in for the ones being read.
    func hours(for scope: WorkScope) -> WorkHours? { latest?.scope == scope ? latest?.hours : nil }

    func load(_ scope: WorkScope) async {
        do {
            let hours = try await bridge.fetch(WorkHours.self, ["work-hours", jsonArg(scope)])
            try Task.checkCancellation()
            guard hours.cells.count == 7 * WorkHours.columns, hours.levels.count == hours.cells.count else {
                throw Bridge.Failure(message: "Incomplete working hours")
            }
            failed = false
            if self.hours(for: scope) != hours { latest = (scope, hours) }
        } catch {
            if !Task.isCancelled { failed = true }
        }
    }
}

extension AppState {
    var workScope: WorkScope {
        WorkScope(
            app: query.app, project: query.project, model: query.model, search: query.search, computer: query.computer)
    }
}
