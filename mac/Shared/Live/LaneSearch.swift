import Foundation

extension LaneBoard {
    func matching(_ term: String) -> Self {
        let term = term.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !term.isEmpty else { return self }
        var board = self
        board.groups = groups.mapValues { $0.filter { $0.matches(term) } }
        return board
    }
}

extension LiveReport.Lane {
    var name: String { title.isEmpty ? (project.isEmpty ? agentName(app) : project) : title }

    func matches(_ term: String) -> Bool {
        var fields = [name, project, branch, app, agentName(app), model, ModelFamily.shortName(model)]
        if let origin { fields.append(origin.name) }
        if wordsHidden != true {
            fields += timeline?.subagents ?? []
            if remote {
                fields.append(state.summary)
                fields += prompts.map(\.text)
            }
        }
        return fields.contains { $0.localizedCaseInsensitiveContains(term) }
    }
}
