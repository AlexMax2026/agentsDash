import ActivityKit
import Foundation

// Live Activity updates must fit in 4 KB. Send bounded series and labels, never session text.
@available(macOS 27.3, *)
struct IslandAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable, Sendable {
        let scene: IslandScene
    }
}

enum IslandScene: Codable, Hashable, Sendable {
    case agents(AgentsScene)
    case mac(MacScene)

    var needs: Int {
        switch self {
        case .agents(let agents): agents.needs
        case .mac(let mac): mac.needs
        }
    }

    var destination: String {
        if needs > 0 { return "monitor" }
        switch self {
        case .agents(let agents): return agents.day ? "overview" : "monitor"
        case .mac: return "overview"
        }
    }

    var sentence: String {
        if needs > 0 { return "\(needs) need\(needs == 1 ? "s" : "") you" }
        switch self {
        case .mac(let mac): return "CPU \(mac.cpu)%" + (mac.watts.map { " · \($0) W" } ?? "")
        case .agents(let agents):
            if let trend = agents.trend {
                return agents.day ? "24h · \(trend.amount) tokens" : "Live · \(trend.amount) tok/min"
            }
            return agents.mood == .paused ? "Paused" : "Waiting for usage"
        }
    }
}

struct IslandTrend: Codable, Hashable, Sendable {
    struct Series: Codable, Hashable, Sendable {
        let name, amount: String
        let rgb: Int
        // Thousandths of the peak stacked column. Negative means no reading.
        let bars: [Int]
    }
    let amount: String
    let series: [Series]
    // Until when the usage of another computer is known: Windows until 14:05.
    var behind: String?
}

struct AgentsScene: Codable, Hashable, Sendable {
    enum Mood: String, Codable, Sendable {
        case needs, done, working, idle, paused, reading
    }
    var mood: Mood
    var needs = 0, working = 0
    var day = false
    var trend: IslandTrend?
}

struct MacScene: Codable, Hashable, Sendable {
    var needs = 0
    let cpu: Int
    let temperature, watts, gpu: Int?
    let memory, download, upload: String
    // The last hour by minute, in percent and watts. -1 where nothing was measured.
    let total, power: [Int]
}
