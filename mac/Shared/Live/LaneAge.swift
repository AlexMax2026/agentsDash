import Foundation

extension LiveReport.Lane {
    func lastReport(at now: Int) -> String? {
        guard outdated else { return nil }
        guard let asOf else { return "Last update unavailable" }
        let day = now - asOf < 12 * 3_600_000 ? "" : shortDay(Date(ms: asOf)) + ", "
        return (closed == true ? "agentsDash was closed at " : "As of ") + day + clockTime(asOf, seconds: false)
    }
}

extension [LiveReport.Behind] {
    var label: String? {
        isEmpty ? nil : map { $0.name + " until " + clockTime($0.until, seconds: false) }.joined(separator: ", ")
    }
    var time: String? { map(\.until).min().map { "until " + clockTime($0, seconds: false) } }
}
