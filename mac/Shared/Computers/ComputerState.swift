import Foundation

extension Page {
    var showsBoth: Bool {
        switch self {
        case .overview, .request, .model, .usage, .history: true
        case .monitor, .annual, .network, .fingerprints, .resources, .settings: false
        }
    }
}

extension Computer {
    var choice: String { here ? Computer.this : id }
}

extension AppState {
    var choosesComputer: Bool {
        guard computers.count > 1 else { return false }
        return switch page {
        case .overview, .model: true
        case .request: back != .monitor && back != .fingerprints
        case .history: true
        case .monitor, .usage, .annual, .network, .fingerprints, .resources, .settings: false
        }
    }

    var scope: ReportScope? {
        switch page {
        case .overview: overview.report?.scope
        case .usage: limits.report?.scope
        case .history where isGateway: refreshed.traffic
        case .request, .model, .history, .fingerprints: currentReport == nil ? nil : refreshed.scope
        case .monitor, .annual, .network, .resources, .settings: nil
        }
    }

    var chosenComputer: Computer? { computers.first { $0.choice == query.computer } }
    var computerChoices: [(value: String, title: String)] {
        [("", "All computers")] + computers.map { ($0.choice, $0.name) }
    }

    func chooseComputer(_ id: String) {
        guard query.computer != id else { return }
        edit { $0.computer = id }
    }

    // Returns false and clears the choice when the requested computer is gone so the page reads again.
    func keep(_ found: [Computer]?, asked: String, scope: ReportScope? = nil) -> Bool {
        let found = found ?? []
        if computers != found { computers = found }
        // The history of a removed computer can still be asked for, which only the scope tells.
        let known = scope.map { $0.unknown != true } ?? found.contains { $0.choice == asked }
        if asked.isEmpty || asked == Computer.this || known { return true }
        // The question of a row, or of a choice that has changed since.
        guard asked == query.computer else { return true }
        chooseComputer("")
        return false
    }

    // For Settings, which has no report that names the computers. A failure leaves the list as it is.
    func loadComputers() async -> Bool {
        guard let found = try? await Bridge.status.fetch(ComputersReply.self, ["computers"]), !Task.isCancelled
        else { return false }
        return keep(found.computers, asked: "")
    }
}

func syncTime(_ updated: Int, now: Date) -> String {
    let time = clockTime(updated, seconds: false)
    let recent = updated >= now.midnight.ms || now.ms - updated < 86_400_000
    return recent ? time : weekday(updated) + " " + time
}
