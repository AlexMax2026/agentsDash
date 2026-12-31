// Times are in milliseconds. Running steps have a null end.
struct LiveReport: Decodable, Sendable {
    let active, needsRestart: Bool
    let heartbeat: Int
    // Nothing is known about the time between `seen` and `now`.
    let now, seen, start: Int
    var minutes: Int { (now - start) / 60_000 }
    // Sessions that need the user. Nil while nothing is known about now.
    let needs: Int?
    var lanes: [Lane]
    // All sessions combined. Nil without bars.
    var time: LiveTime?
    // Nil without bars.
    var usage: Usage?
    let columns: [Column]
    // Omitted when no events are missing.
    let lost: Int?
    let pricing: Pricing?
    var liveWords: Bool?
    var computers: [Computer]?
    // Computers whose latest minutes are not in the charts yet.
    var behind: [Behind]?

    struct Behind: Decodable, Equatable, Sendable {
        let id, name: String
        let until: Int
    }

    struct Lane: Decodable, Identifiable, Sendable {
        let app, thread, title, project, branch, model: String
        var first: Int
        let context: Int
        // The context size at which conversations of this model were compacted during the past week.
        let compaction: Int?
        var state: LaneState
        var origin: SessionOrigin?
        var asOf: Int?
        // The helper heard nothing of its computer for a minute, or was told that agentsDash ends there.
        var stale, closed: Bool?
        // Clock offset added to remote timestamps.
        var shift: Int?
        // This version does not know the step that its computer names.
        var needsUpdate: Bool?
        var wordsHidden: Bool?
        // Since when by the clock of its computer. A mark is compared with that.
        fileprivate(set) var told: Int?
        var remote: Bool { origin?.here == false }
        var outdated: Bool { remote && stale == true }
        var turn: Span?
        // Subagents that still run.
        let running: Int
        // Nil without bars.
        var timeline: Timeline?
        var id: String { app + "/" + thread }
        var prompts: [Prompt] { timeline?.prompts ?? [] }
        var turns: [Turn] { timeline?.turns ?? [] }
    }

    struct Timeline: Decodable, Sendable {
        // agy reports a single duration, apportioned by part length.
        let estimated: Bool
        // Session totals include subagents.
        let tokens, unpriced: Int
        let usd: Double
        var prompts: [Prompt]
        // The first turn may predate the axis. Subagent-only work has no turns.
        var turns: [Turn]
        var cells: [Cell]
        // When a call of the session itself failed.
        var failures: [Int]
        // Since when it is your turn or the session is in error.
        var rest: Int?
        // Subagents active on this axis.
        let subagents: [String]
        var crew: [Span]
        var tips: [Tip]
        // Nil unless the row was requested open.
        var detail: Detail?
    }

    struct Detail: Decodable, Sendable {
        // One for each kind in `Wait.known`.
        var kinds: [Line]
        var agents: [Subagent]
        // How many subagents have no line.
        let hidden: Int
    }

    struct Line: Decodable, Sendable {
        // Milliseconds on the time axis.
        let time: Int
        var state: LaneState?
        var tips: [Tip]
    }

    struct Subagent: Decodable, Identifiable, Sendable {
        let id, name: String
        let time: Int
        // Nil once it has finished.
        var state: LaneState?
        var tips: [Tip]
        var cells: [Cell]
        var failures: [Int]
    }

    // The last interval remains current until the next report.
    struct Tip: Decodable, Sendable {
        var from: Int
        var to: Int?
        // Omit starts before retained turns and ends for running steps.
        var start, end: Int?
        // Set for a single step.
        let wait: Wait?
        // The percent of each kind, for steps that share a column.
        let parts: [Share]?
        let title: String?
        let lines, failures: [String]?
    }

    // The totals include the subagents that worked in this turn.
    struct Turn: Decodable, Sendable {
        var start: Int
        var end: Int?
        let responses, tools, failed, tokens, unpriced: Int
        let usd: Double
        // Milliseconds for each kind in `Wait.known`.
        let split: [Int]
    }

    // One wait at a time. The last kind is local and all others are server-side.
    enum Wait: Int, Decodable, Sendable {
        case think
        // Commands and replies.
        case write
        case edit
        case run
        // An answer in progress. The transcript tells its parts once it is complete.
        case answer

        static let known: [Self] = [.think, .write, .edit, .run]
        static let all = known + [answer]
    }
}

// The helper sends long lists as plain rows to keep each read small.
extension LiveReport {
    struct Span: Decodable, Sendable {
        var start: Int
        var end: Int?

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            start = try row.decode(Int.self)
            end = try row.decodeIfPresent(Int.self)
        }
    }

    // What a bar stands for: one long step, or a column that several share.
    struct Cell: Decodable, Sendable {
        var start: Int
        var end: Int?
        let share: WaitTime

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            start = try row.decode(Int.self)
            end = try row.decodeIfPresent(Int.self)
            share = try WaitTime(thousandths: &row)
        }
    }

    struct Share: Decodable, Equatable, Sendable {
        let wait: Wait
        let percent: Int

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            (wait, percent) = try (row.decode(Wait.self), row.decode(Int.self))
        }
    }

    // The first line of what the user wrote. Empty when the transcript no longer has it.
    struct Prompt: Decodable, Sendable {
        var time: Int
        let text: String

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            time = try row.decode(Int.self)
            text = try row.decode(String.self)
        }
    }

    struct Column: Decodable, Sendable {
        let start, tokens: Int
        let model: String

        init(from decoder: Decoder) throws {
            var row = try decoder.unkeyedContainer()
            start = try row.decode(Int.self)
            model = try row.decode(String.self)
            tokens = try row.decode(Int.self)
        }
    }

    struct Usage: Decodable, Sendable {
        // What one column covers, in milliseconds.
        let step: Int
        let tokens: Amounts
        let cost: Amounts?

        struct Amounts: Decodable, Sendable {
            let total: Double
            // Past-week medians for a column and the full range.
            let usual: Level?
            // The most that one session has used since it started.
            let largest: Double
            // Responses that used tokens but have no price.
            let unpriced: Int
            let top: Double
            // Every model on the axis, in a fixed order.
            let models: [Model]
            let columns: [Bar]
        }

        struct Level: Decodable, Equatable, Sendable { let column, total: Double }

        struct Model: Decodable, Sendable {
            // The tone is the raw value of a SeriesTone.
            let name, tone: String
            let total: Double
        }

        struct Bar: Decodable, Sendable {
            let start: Int
            let total: Double
            let parts: [Part]
        }

        // Model references index into the ordered list.
        struct Part: Decodable, Sendable {
            let model: Int
            let value: Double

            init(from decoder: Decoder) throws {
                var row = try decoder.unkeyedContainer()
                (model, value) = try (row.decode(Int.self), row.decode(Double.self))
            }
        }
    }
}

// Something for each kind of waiting, by its number. It fits in a register.
typealias WaitTime = SIMD8<Double>
extension WaitTime {
    subscript(wait: LiveReport.Wait) -> Double {
        get { self[wait.rawValue] }
        set { self[wait.rawValue] = newValue }
    }
    var server: Double { self[.think] + self[.write] + self[.edit] + self[.answer] }

    init(thousandths row: inout UnkeyedDecodingContainer) throws {
        self = .zero
        for wait in LiveReport.Wait.all { self[wait] = try row.decode(Double.self) / 1000 }
    }
}

extension LiveReport {
    // Apply the preference before display, search, accessibility or reuse of a cached timeline.
    mutating func restrictRemoteWords(_ enabled: Bool?) {
        let allowed = enabled != false && liveWords != false && (enabled == true || liveWords == true)
        for i in lanes.indices {
            if !lanes[i].remote {
                if (computers?.count ?? 0) < 2 { lanes[i].origin = nil }
                continue
            }
            guard !allowed else { continue }
            lanes[i].wordsHidden = true
            lanes[i].state.summary = ""
            lanes[i].state.tool = ""
            lanes[i].state.subagent = ""
            lanes[i].state.label = lanes[i].state.group.neutralLabel
            lanes[i].timeline?.prompts = []
            lanes[i].timeline?.tips = []
            lanes[i].timeline?.detail = nil
        }
    }
}

// Convert remote timestamps to local time before display.
extension LiveReport {
    mutating func useOwnClock() {
        for i in lanes.indices { lanes[i].useOwnClock() }
    }
}

extension LiveReport.Lane {
    fileprivate mutating func useOwnClock() {
        guard told == nil, let shift, shift != 0 else { return }
        told = state.since
        state.since += shift
        first += shift
        turn?.move(shift)
        timeline?.move(shift)
    }
    // What the resident process compares a mark with.
    var marked: Int { told ?? state.since }
}

private protocol Period {
    var start: Int { get set }
    var end: Int? { get set }
}
extension Period {
    fileprivate mutating func move(_ shift: Int) {
        start += shift
        end = end.map { $0 + shift }
    }
}
extension LiveReport.Span: Period {}
extension LiveReport.Cell: Period {}
extension LiveReport.Turn: Period {}

extension Array {
    fileprivate mutating func each(_ change: (inout Element) -> Void) {
        for i in indices { change(&self[i]) }
    }
}

extension LiveReport.Tip {
    fileprivate mutating func move(_ shift: Int) {
        from += shift
        (to, start, end) = (to.map { $0 + shift }, start.map { $0 + shift }, end.map { $0 + shift })
    }
}

extension LiveReport.Timeline {
    fileprivate mutating func move(_ shift: Int) {
        prompts.each { $0.time += shift }
        turns.each { $0.move(shift) }
        cells.each { $0.move(shift) }
        failures.each { $0 += shift }
        rest = rest.map { $0 + shift }
        crew.each { $0.move(shift) }
        tips.each { $0.move(shift) }
        detail?.kinds.each { line in
            line.state?.since += shift
            line.tips.each { $0.move(shift) }
        }
        detail?.agents.each { agent in
            agent.state?.since += shift
            agent.tips.each { $0.move(shift) }
            agent.cells.each { $0.move(shift) }
            agent.failures.each { $0 += shift }
        }
    }
}
