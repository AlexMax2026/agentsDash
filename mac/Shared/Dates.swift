import Foundation

extension Date {
    var ms: Int { Int((timeIntervalSince1970 * 1000).rounded()) }
    init(ms: Int) { self.init(timeIntervalSince1970: Double(ms) / 1000) }
    var midnight: Date { Calendar.current.startOfDay(for: self) }
    var daysSinceMonday: Int { (Calendar.current.component(.weekday, from: self) + 5) % 7 }
    func days(_ count: Int) -> Date { Calendar.current.date(byAdding: .day, value: count, to: self) ?? self }
}

enum HistoryRange: String, CaseIterable, Codable {
    case day = "24h"
    case week = "7d"
    case month = "30d"
    case threeMonths = "3mo"
    case sixMonths = "6mo"
    case oneYear = "1yr"
    case twoYears = "2yr"
    case fiveYears = "5yr"

    // Overview shows the recent ranges, and the History calendar needs whole months. Model offers both.
    static let recent = [day, week, month]
    static let calendar = [threeMonths, sixMonths, oneYear, twoYears, fiveYears]

    var title: String {
        switch self {
        case .day: "Last 24 hours"
        case .week: "Last 7 days"
        case .month: "Last 30 days"
        case .threeMonths: "Last 3 months"
        case .sixMonths: "Last 6 months"
        case .oneYear: "Last year"
        case .twoYears: "Last 2 years"
        case .fiveYears: "Last 5 years"
        }
    }

    func start(through end: Date) -> Date {
        let months: Int
        switch self {
        case .day: return end.days(-1)
        case .week: return end.days(-6)
        case .month: return end.days(-29)
        case .threeMonths: months = 3
        case .sixMonths: months = 6
        case .oneYear: months = 12
        case .twoYears: months = 24
        case .fiveYears: months = 60
        }
        // Subtract from the exclusive end so a range ending March 31 starts on a month boundary.
        return Calendar.current.date(byAdding: .month, value: -months, to: end.days(1))!.midnight
    }

    func edges(at now: Date) -> [Int] {
        guard self == .day else { return boundaries(start(through: now.midnight), now.midnight.days(1)) }
        let hour = Calendar.current.dateInterval(of: .hour, for: now)?.start ?? now
        return (-23...1).map { hour.addingTimeInterval(Double($0) * 3600).ms }
    }
}

// A Monday column in the daily calendar is also one bar in History and Model.
func calendarWeekEdges(_ edges: [Int]) -> [Int] {
    let days = edges.count - 1
    guard days > 0 else { return [] }
    let nextMonday = 7 - Date(ms: edges[0]).daysSinceMonday
    let mondays = stride(from: nextMonday, to: days, by: 7).map { edges[$0] }
    return [edges[0]] + mondays + [edges[days]]
}

func boundaries(_ start: Date, _ until: Date, hours: Bool = false) -> [Int] {
    let calendar = Calendar.current
    var d = start
    var a = [Int]()
    while d < until {
        a.append(d.ms)
        guard let next = calendar.date(byAdding: hours ? .hour : .day, value: 1, to: d), next > d else { break }
        d = hours ? next : calendar.startOfDay(for: next)
    }
    return a + [until.ms]
}

func clockTime(_ ms: Int?, seconds: Bool = true) -> String {
    guard let ms else { return "—" }
    let style = Date.FormatStyle().hour(.twoDigits(amPM: .omitted)).minute()
    return Date(ms: ms).formatted(seconds ? style.second() : style)
}
func shortDay(_ d: Date) -> String { d.formatted(.dateTime.month(.abbreviated).day()) }
