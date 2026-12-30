import Foundation

// The parts of a usage that the log does not count itself, as the helper works them out.
struct TokenParts: Decodable, Sendable, Equatable {
    let uncached, other: Int?
    let inconsistent: Bool
}

struct Inspector: Decodable, Sendable {
    // What the helper tells about an event besides the log, see src/activity/reports/sessions/nodes.rs.
    struct Node: Decodable, Sendable {
        // Oldest first.
        let children: [EventName]
        let failed, inferred, inconsistent: Bool
        // From a call to its result.
        let elapsed: Int?
        // Logged bytes at and below the event, by direction and in the order of Stats.mix.
        // Nil without any content that matches the current filters.
        let sent, received: Int?
        let mix: [Int]
        let uncached, other: Int?

        var tokens: TokenParts { TokenParts(uncached: uncached, other: other, inconsistent: inconsistent) }
    }

    let events: [Event]
    let rows: [EventName]
    let offset, count: Int
    let number, executions, failures, reasoning: Int?
    let older, newer: EventName?
    let turn: String?
    let stats: Stats?
    // Of the turn's usage as one.
    let breakdown: TokenParts?
    let partial, incomplete, source, running: Bool?
    // Events that the numbers miss. Only there when there are any.
    let lost: Int?
    let terminal: Event?
    private let entries: [EventName: (event: Event, node: Node)]

    private enum CodingKeys: String, CodingKey {
        case events, nodes, rows, offset, count, number, older, newer, executions, failures, reasoning, turn, stats,
            breakdown, partial, incomplete, source, running, lost
    }

    init(from decoder: Decoder) throws {
        let reply = try decoder.container(keyedBy: CodingKeys.self)
        func optional<T: Decodable>(_ key: CodingKeys) throws -> T? { try reply.decodeIfPresent(T.self, forKey: key) }
        events = try reply.decode([Event].self, forKey: .events)
        let nodes = try reply.decode([Node].self, forKey: .nodes)
        guard nodes.count == events.count, nodes.allSatisfy({ $0.mix.count == ContentClass.allCases.count }) else {
            throw DecodingError.dataCorruptedError(forKey: .nodes, in: reply, debugDescription: "Incomplete nodes")
        }
        entries = Dictionary(
            zip(events, nodes).map { ($0.id, (event: $0, node: $1)) }, uniquingKeysWith: { first, _ in first })
        terminal = events.first { $0.kind == "Turn" }
        rows = try reply.decode([EventName].self, forKey: .rows)
        offset = try reply.decode(Int.self, forKey: .offset)
        count = try reply.decode(Int.self, forKey: .count)
        number = try optional(.number)
        older = try optional(.older)
        newer = try optional(.newer)
        executions = try optional(.executions)
        failures = try optional(.failures)
        reasoning = try optional(.reasoning)
        turn = try optional(.turn)
        stats = try optional(.stats)
        breakdown = try optional(.breakdown)
        partial = try optional(.partial)
        incomplete = try optional(.incomplete)
        source = try optional(.source)
        running = try optional(.running)
        lost = try optional(.lost)
    }

    var title: String {
        if let number { return "Turn \(number)" }
        if let turn, turn.hasPrefix("auto-compact-") { return "Compaction" }
        return "Session events"
    }
    func event(_ id: EventName?) -> Event? {
        guard let id else { return nil }
        return entries[id]?.event
    }
    func node(_ e: Event) -> Node? { entries[e.id]?.node }
    func children(_ id: EventName) -> [Event] {
        entries[id]?.node.children.compactMap(event) ?? []
    }
    func branch(_ e: Event) -> [Event] {
        children(e.id).flatMap { [$0] + children($0.id) }
    }
    func failed(_ e: Event) -> Bool { node(e)?.failed == true }
    func root(_ e: Event) -> Event {
        guard let parent = event(e.parent_id) else { return e }
        return event(parent.parent_id) ?? parent
    }
    func elapsed(_ e: Event) -> Int? { node(e)?.elapsed }
    func selected(_ id: EventName?) -> Event? {
        event(id) ?? event(rows.first) ?? terminal
    }
}

extension Event {
    var isCall: Bool { ["Command", "Tool call", "File tool", "Image tool"].contains(kind) }
    var displayName: String {
        if let n = response_number { return "Call \(n)" }
        if kind == "Source" { return label }
        if kind == "Turn" { return statusName(label) }
        if kind == "Execution", let exit, exit != 0 { return "Execution · exit \(exit)" }
        return isCall ? actionName(label) : kind
    }
    // Below the name. A call keeps the tool as it was logged, which finds it again in the log.
    var detail: String { isCall ? label : statusName(label) }
    var fullName: String {
        guard isCall else { return displayName }
        return AgentAction(tool: label).map { $0.rawValue + " · " + label } ?? label
    }
    var symbol: String {
        switch kind {
        case "Usage": "cube"
        case "Reply": "text.bubble"
        case "Prompt": "person"
        case "Tool result": "arrow.turn.down.right"
        case "Execution": "terminal"
        case "Turn": "arrow.triangle.branch"
        case "Context": "slider.horizontal.3"
        case "Error": "exclamationmark.triangle"
        default: isCall ? "wrench.and.screwdriver" : "doc.text"
        }
    }
    var inferred: Bool { link?.hasPrefix("Inferred") == true }
    var preciseTime: String {
        clockTime(time) + String(format: ".%03d", time % 1000)
    }
}

func inspectorSeconds(_ ms: Int) -> String { String(format: "%.3f s", Double(ms) / 1000) }
func inspectorDuration(_ ms: Int) -> String {
    ms >= 60000 ? "\(ms / 60000)m \(ms / 1000 % 60)s" : inspectorSeconds(ms)
}
func inspectorBytes(_ n: Int) -> String { number(n) + " B" }
