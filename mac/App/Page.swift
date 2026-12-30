import Foundation

enum Page: String, CaseIterable, Codable {
    case overview = "Overview"
    case monitor = "Monitor"
    case request = "Request"
    case model = "Model"
    case usage = "Usage"
    case history = "History"
    case annual = "Annual"
    case network = "Network"
    case fingerprints = "Fingerprints"
    case resources = "Resources"
    case settings = "Settings"
    // Saved views and launch flags keep the raw value.
    var title: String { self == .request ? "Sessions" : self == .resources ? "Resource" : rawValue }
    var group: String? {
        switch self {
        case .overview: "Workspace"
        case .model: "Analytics"
        case .network: "Tools"
        default: nil
        }
    }
    var icon: String {
        switch self {
        case .overview: "square.grid.2x2"
        case .monitor: "gauge.with.needle"
        case .request: "point.3.connected.trianglepath.dotted"
        case .model: "cpu"
        case .usage: "chart.line.downtrend.xyaxis"
        case .history: "calendar"
        case .annual: "sparkles"
        case .network: "globe"
        case .fingerprints: "touchid"
        case .resources: "memorychip"
        case .settings: "gearshape"
        }
    }
}

extension Page {
    static func annualYear(at date: Date) -> Int? {
        let fields = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: date)
        guard let year = fields.year, let day = fields.day else { return nil }
        if fields.month == 12 && day >= 25 { return year }
        if fields.month == 1 && day <= 7 { return year - 1 }
        return nil
    }
}
