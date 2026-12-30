import Foundation

// What tools do and how states read, in the same words for all agents. The lists are in
// src/activity/reports/words.rs.
enum AgentAction: String, CaseIterable, Decodable, Sendable {
    case run = "Run command", read = "Read file", edit = "Edit file", write = "Write file"
    case search = "Search web", start = "Start subagent", message = "Message agent"
    case ask = "Ask you", plan = "Update plan"

    // Nil for every other tool. A connector can use the same names for something else.
    init?(tool: String) {
        guard let action = ToolWords.of(tool).action else { return nil }
        self = action
    }
}

private struct ToolWords: Decodable, Sendable {
    let action: AgentAction?
    let name, noun: String

    static let of = Rule<Self> { agentsdash_tool($0) }
    static let status = Rule<String> { agentsdash_status($0) }
}

func actionName(_ tool: String) -> String { ToolWords.of(tool).name }

// The same inside a sentence: command, read_page call.
func callNoun(_ tool: String) -> String { ToolWords.of(tool).noun }

// The state of a session, and the label of an event. Others show as they are.
func statusName(_ status: String) -> String { ToolWords.status(status) }
