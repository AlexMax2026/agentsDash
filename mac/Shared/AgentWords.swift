import Foundation

// Display labels only. Filters, colors and storage use logged names.

// As the logs and the filters name them. Every list keeps this order.
let agentApps = ["Codex", "Claude Code", "agy"]

func agentName(_ app: String) -> String { app == "agy" ? "Antigravity" : app }

func inAgentOrder(_ apps: some Sequence<String>) -> [String] {
    let apps = Set(apps)
    return agentApps.filter(apps.contains) + apps.subtracting(agentApps).sorted()
}

func groupName(_ group: String) -> String { group == "App" ? "Agent" : group }

func planName(_ plan: String, app: String) -> String {
    if plan.isEmpty { return app == "agy" ? "—" : "Unknown" }
    if app == "Codex" {
        if plan == "prolite" { return "Pro 100" }
        if plan == "pro" { return "Pro 200" }
    }
    return plan.split(separator: "_").map { $0.prefix(1).uppercased() + $0.dropFirst() }.joined(separator: " ")
}
