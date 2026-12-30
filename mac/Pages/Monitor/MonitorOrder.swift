import Foundation

// A presentation order for the full reading, after the board has reused any cached timelines.
struct MonitorOrder: Codable, Equatable {
    enum Field: String, Codable, CaseIterable {
        case status, prompt, started, elapsed, project, title, agent, model, running, context, usage

        func label(priced: Bool) -> String {
            switch self {
            case .status: "Status"
            case .prompt: "Last prompt"
            case .started: "Start time"
            case .elapsed: "Time in state"
            case .project: "Project"
            case .title: "Session title"
            case .agent: "Agent"
            case .model: "Model"
            case .running: "Subagents"
            case .context: "Context"
            case .usage: priced ? "API value" : "Tokens"
            }
        }

        var alphabetical: Bool { [.project, .title, .agent, .model].contains(self) }

        func direction(ascending: Bool) -> String {
            switch self {
            case .status: "Default"
            case .prompt, .started: ascending ? "Oldest first" : "Newest first"
            case .elapsed: ascending ? "Shortest first" : "Longest first"
            case .running: ascending ? "Fewest first" : "Most first"
            case .context, .usage: ascending ? "Lowest first" : "Highest first"
            default: ascending ? "A–Z" : "Z–A"
            }
        }

        func place(_ lane: LiveReport.Lane, now: Int) -> String {
            let model = ModelFamily.shortName(lane.model)
            var parts = [lane.project, lane.branch]
            if self == .model { parts.insert(model, at: 0) } else { parts.append(model) }
            if self == .agent { parts.insert(agentName(lane.app), at: 0) }
            if self == .started || self == .prompt {
                let time = self == .started ? lane.first : lane.prompts.last?.time
                let date = time.map { Date(ms: $0) }
                let day = date.flatMap { Calendar.current.isDate($0, inSameDayAs: Date(ms: now)) ? nil : shortDay($0) }
                parts.insert((day.map { $0 + " " } ?? "") + clockTime(time), at: 0)
            }
            if let origin = lane.origin { parts.insert(origin.name, at: 0) }
            return parts.filter { !$0.isEmpty }.joined(separator: " · ")
        }
    }

    var field: Field = .status
    var ascending = false

    func selecting(_ next: Field) -> Self {
        Self(field: next, ascending: next == field && next != .status ? !ascending : next.alphabetical)
    }

    // Read each display key once, including short model names. The timer alone cannot change the order.
    func ranking(_ lanes: [LiveReport.Lane], priced: Bool) -> [String]? {
        guard field != .status else { return nil }
        func values<T>(_ read: (LiveReport.Lane) -> T?, compare: (T, T) -> ComparisonResult) -> [String] {
            lanes.map { (id: $0.id, name: $0.name, value: read($0)) }.sorted { a, b in
                switch (a.value, b.value) {
                case let (x?, y?):
                    let result = compare(x, y)
                    if result != .orderedSame { return result == (ascending ? .orderedAscending : .orderedDescending) }
                case (nil, _?): return false
                case (_?, nil): return true
                case (nil, nil): break
                }
                let title = a.name.localizedStandardCompare(b.name)
                return title == .orderedSame ? a.id < b.id : title == .orderedAscending
            }.map(\.id)
        }
        if field.alphabetical {
            return values({ lane -> String? in
                let text = switch field {
                case .project: lane.project
                case .title: lane.title
                case .agent: agentName(lane.app)
                default: ModelFamily.shortName(lane.model)
                }
                return text.isEmpty ? nil : text
            }, compare: { $0.localizedStandardCompare($1) })
        }
        return values({ lane -> Double? in
            switch field {
            case .prompt: lane.prompts.last.map { Double($0.time) }
            case .started: Double(lane.first)
            case .elapsed: -Double(lane.state.since)
            case .running: Double(lane.running)
            case .context: lane.context > 0 ? Double(lane.context) : nil
            case .usage: lane.usageValue(priced: priced)
            default: nil
            }
        }, compare: { $0 == $1 ? .orderedSame : $0 < $1 ? .orderedAscending : .orderedDescending })
    }
}

extension LiveReport.Lane {
    func usageValue(priced: Bool) -> Double? {
        guard let timeline else { return nil }
        if !priced { return Double(timeline.tokens) }
        return timeline.tokens > 0 && timeline.usd == 0 ? nil : timeline.usd
    }
}

extension LaneBoard {
    // A row's group still drives its alert, badge and actions even when the section headers are hidden.
    func ranked(_ ids: [String]) -> (active: [LiveReport.Lane], quiet: [LiveReport.Lane]) {
        func arrange(_ lanes: [LiveReport.Lane]) -> [LiveReport.Lane] {
            var byID = Dictionary(uniqueKeysWithValues: lanes.map { ($0.id, $0) })
            let ranked = ids.compactMap { byID.removeValue(forKey: $0) }
            return byID.isEmpty ? ranked : ranked + lanes.filter { byID[$0.id] != nil }
        }
        return (arrange(self[.needs] + self[.yours] + self[.working]), arrange(self[.quiet]))
    }
}
