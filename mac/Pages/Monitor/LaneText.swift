import SwiftUI

extension LiveReport.Wait {
    var title: String {
        switch self {
        case .think: "Thinking"
        case .write: "Writing"
        case .edit: "Editing"
        case .run: "Running"
        case .answer: "Awaiting model"
        }
    }
    var note: String {
        switch self {
        case .think: "The model has your request and shows nothing yet: it waits in line, reads the context and reasons."
        case .write: "The model writes a command or a reply."
        case .edit: "The model writes a change to a file. Saving it takes milliseconds."
        case .run: "Time spent running commands, tests, file reads and other tools locally."
        case .answer: "Thinking or writing shows once the answer is complete."
        }
    }
}

// Rounded, for sums in a narrow column: 45 s, 12 min, 1h 05m.
func brief(_ ms: Int) -> String {
    let minutes = Int((Double(max(0, ms)) / 60_000).rounded())
    if ms < 59_500 { return "\(Int((Double(max(0, ms)) / 1000).rounded())) s" }
    return minutes < 60 ? "\(minutes) min" : timer(minutes * 60_000)
}

extension LiveTime {
    func heading(at clock: LiveClock) -> (key: TrackKey?, title: String, note: String) {
        switch verdict {
        case .nobody: return (nil, "Idle", "No active turns")
        case .you(let sessions, let since):
            return (.you, "User input", countLabel(sessions, "session") + ", longest " + brief(clock.now - since))
        case .answer: return (.wait(.answer), LiveReport.Wait.answer.title, "No answer is complete yet")
        case .kinds(let kinds, let usual):
            let names = kinds.enumerated().map { $0 == 0 ? $1.wait.title : $1.wait.title.lowercased() }
            let shares = kinds.map { "\($0.percent)%" }.joined(separator: " and ")
            return (
                kinds.first.map { .wait($0.wait) }, names.joined(separator: " and "),
                shares + " of the time" + (usual.map { ", usual \($0)%" } ?? ""))
        }
    }

    // What is behind a sum, from the most to the fewest words.
    func details(_ wait: LiveReport.Wait) -> [String] {
        guard spent[wait.rawValue] > 0 else { return [] }
        switch wait {
        case .think:
            guard let thought else { return [] }
            let step = duration(thought.now) + " a step"
            return (thought.above.map { [step + ", " + times($0) + " usual"] } ?? []) + [step]
        case .write:
            return switch writing {
            case .commands: ["mostly commands", "commands"]
            case .replies: ["mostly replies"]
            case .both: ["commands and replies", "half commands"]
            case nil: []
            }
        case .edit: return [countLabel(changes, "change")]
        case .run:
            let longest = programs.map { $0.name + " " + brief($0.time) }
            return longest.indices.reversed().map { longest[...$0].joined(separator: ", ") }
        case .answer: return []
        }
    }
}

extension LaneState.Group {
    var title: String {
        switch self {
        case .needs: "Attention"
        case .yours: "Ready for input"
        case .working: "Working"
        case .quiet: "Quiet"
        }
    }
    var icon: String {
        switch self {
        case .needs: "hand.raised.fill"
        case .yours: "text.bubble"
        case .working: "clock"
        case .quiet: "minus.circle"
        }
    }
    var tint: Color {
        switch self {
        case .needs: gold
        case .yours: aqua
        case .working, .quiet: secondaryInk
        }
    }
    var note: String {
        switch self {
        case .needs: "Approvals first, then longest wait"
        case .yours: "Longest wait first"
        case .working: "By start time"
        case .quiet: "Idle for 45 min or marked done"
        }
    }
}

extension LaneState {
    // The side that the row waits for. Other states have an icon instead.
    var wait: LiveReport.Wait? {
        switch phase {
        case .model: .answer
        case .tool: .run
        default: nil
        }
    }
    // A row names the side first. What runs there comes in the line below.
    var heading: String { phase == .tool ? LiveReport.Wait.run.title : label }

    var icon: String {
        switch phase {
        case .model: "sparkle"
        case .tool: [.read, .write, .edit].contains(AgentAction(tool: tool)) ? "doc.text" : "terminal"
        case .agents: "arrow.triangle.branch"
        case .background: "terminal"
        case .done: "text.bubble"
        case .stalled: "exclamationmark.triangle.fill"
        case .error: "xmark.octagon.fill"
        case .limit: "clock"
        case .question: "questionmark.bubble.fill"
        case .approval: "hand.raised.fill"
        }
    }

    var tint: Color {
        switch phase {
        case .approval, .question: gold
        case .stalled, .error: danger
        case .done: aqua
        case .limit: secondaryInk
        case .model, .tool, .agents, .background: slow || retry != nil ? gold : secondaryInk
        }
    }

    var summaryLabel: String {
        switch phase {
        case .done: "Reply"
        case .approval: "Review"
        case .question: "Asks"
        case .error: "Error"
        case .limit: "Reason"
        case .stalled: "Last"
        case .agents: "Agents"
        case .model: retry == nil ? "Step" : "Retry"
        case .tool: "Tool"
        case .background: "Job"
        }
    }

    func statusHint(app: String) -> String {
        if group == .quiet { return marked ? "Marked done" : summary }
        switch phase {
        case .approval:
            let agent = agentName(app)
            return logged ? "Approval in \(agent)" : "Approval inferred in \(agent) · No \(callNoun(tool)) start logged"
        case .question: return "Answer in " + agentName(app)
        case .done: return "Quiet at " + clockTime(since + 45 * 60_000, seconds: false)
        case .background: return "Ready at " + clockTime(since + 5 * 60_000, seconds: false)
        case .model, .tool, .stalled:
            guard let late else { return summary }
            let limits = "Slow after \(duration(late.slow)) · Stalled after \(duration(late.stalled))"
            guard let usual else { return limits }
            return "50% within \(duration(usual.p50)) · 95% within \(duration(usual.p95)) · 99% within \(duration(usual.p99))\n" + limits
        case .agents, .error, .limit: return summary
        }
    }
}

extension LiveReport.Lane {
    // Another computer tells the name of a step, and keeps what it is about.
    var explanation: String {
        if needsUpdate == true { return "Step needs a newer agentsDash" }
        return remote && state.summary.isEmpty && state.label != state.heading ? state.label : state.summary
    }
    var updateHint: String? {
        needsUpdate == true ? "\(origin?.name ?? "The other computer") has a newer agentsDash. Update the local app to see the step." : nil
    }
    // The expanded row already shows the summary alongside the prompt, but not the step of another computer.
    func subtitle(open: Bool, clock: LiveClock) -> String {
        if clock.stale { return "Seen " + ago(clock.now - clock.seen) }
        guard open, explanation == state.summary else { return explanation }
        let ended = [.done, .error, .limit, .background].contains(state.phase)
        return (ended ? "Ended " : "Since ") + clockTime(state.since)
    }
}
