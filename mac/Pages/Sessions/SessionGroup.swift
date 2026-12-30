struct SessionGroup: Identifiable {
    let root: SessionRow
    // Largest first, as the helper orders them.
    let subagents: [SessionRow]
    let running, attention: Int
    // The root with all its subagents. Reports from before families leave it out.
    let stats: Stats?
    var id: String { root.id }

    static func list(_ rows: [SessionRow], _ places: [SessionGroupPlaces]) -> [Self] {
        places.map {
            Self(
                root: rows[$0.root], subagents: $0.subagents.map { rows[$0] },
                running: $0.running, attention: $0.attention, stats: $0.stats)
        }
    }

    var members: [SessionRow] { [root] + subagents }
    var tokens: Int { stats?.tokens ?? members.reduce(0) { $0 + $1.tokens } }
    var subagentTokens: Int { max(0, tokens - root.tokens) }
    var first: Int? { stats?.first ?? members.compactMap(\.stats.first).min() }
    var last: Int? { stats?.last ?? members.compactMap(\.stats.last).max() }
    var responses: Int { stats?.responses ?? total(\.responses) }
    var tools: Int { stats?.tools ?? total(\.tools) }
    var cost: Double? { stats?.cost ?? sum(members.map(\.stats.cost)) }
    var subagentCost: Double? { sum(subagents.map(\.stats.cost)) }
    // Minutes of each agent, added up. Agents can work in the same minute.
    var subagentMinutes: Int { subagents.reduce(0) { $0 + $1.stats.minutes } }

    func fraction(_ row: SessionRow) -> Double { tokens > 0 ? Double(row.tokens) / Double(tokens) : 0 }
    // 1 for the largest subagent.
    func rank(_ row: SessionRow) -> Int? { subagents.firstIndex { $0.id == row.id }.map { $0 + 1 } }
    func contains(_ row: SessionRow) -> Bool { members.contains { $0.id == row.id } }

    var split: String {
        let main = Double(root.tokens), all = Double(max(1, tokens))
        return "\(number(tokens)) tokens in all\nMain agent \(compact(root.tokens)) · \(share(main / all))\n"
            + "\(countLabel(subagents.count, "subagent")) \(compact(subagentTokens)) · \(share(Double(subagentTokens) / all))"
    }

    private func total(_ key: KeyPath<Stats, Int>) -> Int { members.reduce(0) { $0 + $1.stats[keyPath: key] } }
    private func sum(_ costs: [Double?]) -> Double? {
        let known = costs.compactMap { $0 }
        return known.isEmpty ? nil : known.reduce(0, +)
    }
}

// Folded subagents in one line. Those needing attention come first.
struct SubagentSummary: Equatable {
    let count, running, attention: Int

    init(_ group: SessionGroup, without selected: String?) {
        let kept = group.subagents.first { $0.id == selected }
        count = group.subagents.count - (kept == nil ? 0 : 1)
        running = group.running - (kept?.state == "Working" ? 1 : 0)
        attention = group.attention - (kept?.state == "Attention" ? 1 : 0)
    }
    var note: String? {
        if attention > 0 { return "\(attention) need\(attention == 1 ? "s" : "") attention" }
        return running > 0 ? "\(running) running" : nil
    }
    var help: String { "\(running) running · \(attention) needing attention · \(count - running - attention) idle" }
}

extension SessionRow {
    var displayTitle: String {
        if let title, !title.isEmpty { return title }
        return project.isEmpty ? agentName(app) : project
    }

    // Codex IDs start with a timestamp, so nearby sessions only differ at the end.
    var shortID: String { String(thread.suffix(4)) }

    // A subagent is named after its task.
    var subagentTitle: String {
        if let title, !title.isEmpty { return title }
        return "Subagent " + shortID
    }

    var tokens: Int { stats.tokens ?? 0 }
}

extension AppState {
    func sessionOwner(_ row: SessionRow) -> String? {
        let origins = row.origins
        guard !origins.isEmpty, computers.count > 1 || origins.count > 1 || !row.isLocal else { return nil }
        return origins.map(\.name).joined(separator: " + ")
    }
}
