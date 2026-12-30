import Foundation

// What the pointer is over, in words.
struct TrackReading: Equatable {
    struct Part: Equatable, Identifiable {
        let wait: LiveReport.Wait
        let text: String
        var id: LiveReport.Wait { wait }
    }
    struct Model: Equatable, Identifiable {
        let name: String
        let tone: SeriesTone
        let text: String
        var id: String { name }
    }
    struct Usage: Equatable {
        let title: String
        let models: [Model]
    }
    struct Turn: Equatable {
        let prompt: String
        let totals: [String]
        // Milliseconds for each kind in `Wait.known`.
        let split: [Int]
    }

    var wait: LiveReport.Wait?
    var title: String
    var time = ""
    var parts = [Part]()
    var lines = [String]()
    var failures = [String]()
    var usage: Usage?
    var turn: Turn?
    // The time it is about, to mark it in the row.
    var span: ClosedRange<Int>?

    static let nothing = Self(title: "No activity")
}

extension TrackReading {
    static func lane(_ lane: LiveReport.Lane, at time: Int, on axis: TimeAxis) -> Self {
        guard let timeline = lane.timeline else { return nothing }
        var reading = tip(timeline.tips, at: time, estimated: timeline.estimated, on: axis) ?? nothing
        let busy = timeline.crew.count { $0.start <= time && time <= $0.end ?? .max }
        if busy > 0 { reading.lines.append(countLabel(busy, "subagent") + " at work") }
        reading.turn = turn(lane, at: time, on: axis)
        return reading
    }

    static func line(_ line: LaneLine, at time: Int, on axis: TimeAxis) -> Self {
        tip(line.tips, at: time, estimated: line.estimated, on: axis) ?? Self(title: nothing.title, lines: [line.name])
    }

    static func charts(_ time: LiveTime, _ usage: LiveUsage, at moment: Int, on axis: TimeAxis) -> Self {
        let column = usage.column(at: moment).flatMap { $0.total > 0 ? $0 : nil }
        let working = time.working(at: moment)
        let count = share(working.sum())
        let start = max(axis.start, moment / time.step * time.step)
        let end = min(axis.clock.now, (moment / time.step + 1) * time.step)
        let busy = working.sum() >= 0.05
        return Self(
            title: busy ? count + (count == "1" ? " session" : " sessions") + " at work" : "Idle",
            time: clockTime(start) + " – " + clockTime(end),
            parts: LiveReport.Wait.all.filter { busy && working[$0] >= 0.05 }
                .map { .init(wait: $0, text: working[$0].formatted(.number.precision(.fractionLength(1)))) },
            usage: column.map { column in
                Usage(
                    title: usage.priced ? "≈ " + usage.text(column.total) : usage.text(column.total) + " tokens",
                    // In the order of the stack, from the top.
                    models: column.parts.reversed().map { part in
                        .init(name: part.model.name, tone: part.model.tone, text: usage.text(part.value))
                    })
            },
            span: busy || column != nil ? start...end : nil)
    }

    private static func share(_ value: Double) -> String {
        value.formatted(.number.precision(.fractionLength(0...1)))
    }

    private static func since(_ start: Int, _ end: Int, on axis: TimeAxis) -> String {
        end >= axis.clock.seen ? "Since " + clockTime(start) : clockTime(start) + " – " + clockTime(end)
    }

    private static func tip(_ tips: [LiveReport.Tip], at time: Int, estimated: Bool, on axis: TimeAxis) -> Self? {
        // The last moment belongs to what goes on now.
        let seen = axis.clock.seen, time = min(time, seen - 1)
        guard let tip = tips.last(where: { $0.from <= time }), time < tip.to ?? .max else { return nil }
        let end = min(tip.end ?? seen, seen), title = tip.title ?? ""
        guard let start = tip.start else {
            return Self(title: title, time: "Until " + clockTime(end), span: axis.start...end)
        }
        guard start <= end else { return nil }
        let length = duration(end - start)
        var reading = Self(
            wait: tip.wait, title: title + " · " + length, time: since(start, end, on: axis),
            parts: (tip.parts ?? []).map { .init(wait: $0.wait, text: "\($0.percent)%") }, lines: tip.lines ?? [],
            failures: tip.failures ?? [], span: start...end)
        if let wait = tip.wait {
            reading.title = wait.title + " · " + wait.length(end - start, estimated: estimated)
            if wait == .answer { reading.lines.append(wait.note) }
        } else if tip.parts != nil {
            reading.title = length + " " + title
        }
        return reading
    }

    private static func turn(_ lane: LiveReport.Lane, at time: Int, on axis: TimeAxis) -> Turn? {
        guard let turn = lane.turns.last(where: { $0.start <= time }) else { return nil }
        let end = turn.end ?? axis.clock.seen
        let name = turn.end == nil ? "Turn so far" : time > end ? "Turn before" : "Whole turn"
        return Turn(
            prompt: lane.prompt(in: turn, until: time),
            totals: [
                [name, duration(end - turn.start), turn.work].joined(separator: " · "),
                ([compact(turn.tokens, digits: 3) + " tokens"] + [turn.cost].compactMap { $0 }).joined(separator: " · "),
            ],
            split: turn.split)
    }
}

extension LiveReport.Lane {
    func lastPrompt(in turn: LiveReport.Turn, until time: Int = .max) -> LiveReport.Prompt? {
        prompts.last { $0.time >= turn.start && $0.time <= min(time, turn.end ?? .max) }
    }

    func prompt(in turn: LiveReport.Turn, until time: Int = .max) -> String {
        guard let last = lastPrompt(in: turn, until: time) else { return "Started without a prompt from you" }
        return last.text.isEmpty ? "Your prompt at " + clockTime(last.time) : "“" + last.text + "”"
    }
}

extension LiveReport.Wait {
    func length(_ time: Int, estimated: Bool) -> String {
        (estimated && [.think, .write, .edit].contains(self) ? "≈ " : "") + duration(time)
    }
}

extension LiveReport.Turn {
    var work: String {
        tools == 0 ? "no tool calls" : countLabel(tools, "tool call") + (failed > 0 ? ", \(number(failed)) failed" : "")
    }
    var cost: String? { usd > 0 ? "≈ " + dollars(usd) : unpriced > 0 ? "Unpriced" : nil }
}
