import Foundation

// What the resident process reports. Both apps show this state and keep none of their own.
// See src/app/host/mod.rs.
struct HostState: Decodable, Equatable, Sendable {
    struct Collection: Decodable, Equatable, Sendable {
        enum Phase: String, Decodable, Sendable {
            case starting, running, delayed, stopping, paused, failed
        }
        let state: Phase
        let issue: String?

        var title: String {
            switch state {
            case .starting: "Starting collector…"
            case .running: "Collector running"
            case .delayed: "Collector heartbeat delayed"
            case .stopping: "Stopping collector…"
            case .paused: "Collector stopped"
            case .failed: "Collector stopped by an error"
            }
        }
        var active: Bool { state == .running || state == .delayed }
        var changing: Bool { state == .starting || state == .stopping }
    }

    let build: String
    let collection: Collection
    let calibration: Calibration
    let gateway: HubState?
    let evaluating, ending: Bool
    // Sessions that need the user. Nil while nothing is known about them.
    let attention: Int?
    struct AttentionCount: Decodable, Equatable, Sendable {
        let name: String
        let count: Int
    }
    // Nil while there is only one computer.
    var attentionByComputer: [AttentionCount]?
    var island = IslandState()
    var compared: Comparison?
    // The full settings come from link-statements. Only follow changes that matter to an open page.
    struct Connection: Decodable, Equatable, Sendable {
        struct Peer: Decodable, Identifiable, Equatable, Sendable {
            struct Progress: Decodable, Equatable, Sendable { let received, total: Int }
            let id, book: [UInt8]
            let name, system: String
            let paired: Int
            let received: Int?
            let progress: Progress?
            let problem: String?
        }
        struct Question: Decodable, Identifiable, Equatable, Sendable {
            struct Action: Decodable, Identifiable, Equatable, Sendable { let id, label: String }
            let id, title, detail: String
            let actions: [Action]
        }
        struct Backup: Decodable, Equatable, Sendable {
            let times: [Int]
            let folder: String
            let available: Bool
            let problem: String?
        }
        let questions: [Question]?
        let own: [UInt8]?
        let backup: Backup?
        let peers: [Peer]?
        let liveWords: Bool?
        let problem, name: String?
    }
    var connection: Connection?
    var questions: [Connection.Question]?
    // The collector can clear a question before the next connection update.
    var pendingQuestions: [Connection.Question] { questions ?? connection?.questions ?? [] }

    var gatewayListening: Bool { gateway?.state == "Listening" }

    // Without a window macOS may slow the menu bar app down. That would delay indexing, the gateway, the island
    // and the answers to paired computers. Those get the history even while collection is stopped.
    var needsFullSpeed: Bool {
        collection.active || collection.changing || evaluating || island.on || connection?.peers?.isEmpty == false
    }
}

// The last comparison of the index with the totals that the clients keep themselves.
struct Comparison: Decodable, Equatable, Sendable {
    let time: Int
    // Sessions that the index misses.
    let missing: Int
}

// What the user chose to show beside the camera, and what became of it.
struct IslandState: Decodable, Equatable, Sendable {
    enum Scene: String, Codable, CaseIterable, Sendable {
        case agents, day, mac

        var label: String {
            switch self {
            case .agents: "Live"
            case .day: "24h"
            case .mac: "System"
            }
        }

        var detail: String {
            switch self {
            case .agents: "Tokens per minute by model over the last hour."
            case .day: "Hourly token usage by agent."
            case .mac: "CPU usage, power and temperature."
            }
        }
    }
    enum Status: String, Codable, Sendable {
        case off = ""
        case showing, blocked, failed
        // macOS starts it only for an app in front, so it waits for the user to ask.
        case waiting
    }
    var on = false
    var shows = Scene.agents
    var opens = false
    var status = Status.off
    var asked = 0
}

struct IslandRequest: Encodable {
    var on: Bool
    var shows: IslandState.Scene
    var opens: Bool
    // Show it now. The app that asks must be in front.
    var ask = false

    init(_ state: IslandState) { (on, shows, opens) = (state.on, state.shows, state.opens) }
}
struct IslandReport: Encodable { let status: IslandState.Status }

struct Calibration: Decodable, Equatable, Sendable {
    enum Phase: String, Decodable, Sendable {
        case idle, queued, discovering, indexing, complete, interrupted
    }
    var phase: Phase = .queued
    var found = 0, checked = 0, changed = 0, failures = 0, stamp = 0
    var app = ""
    var running: Bool { phase == .queued || phase == .discovering || phase == .indexing }
    var percent: Int { found > 0 ? min(100, checked * 100 / found) : 0 }
}

struct Policy: Codable, Equatable, Sendable {
    var app = "", direction = "Up", model = "", session = "", project = "", keyword = "", action = "Ask"
}
struct HubConfig: Codable, Equatable, Sendable {
    var enabled: Bool
    var port: Int
    var dev: Bool
    var timeout, days, limit_mb: Int
    var rules: [Policy]
    var origins: [String]
}
struct Review: Decodable, Identifiable, Equatable, Sendable {
    let id, deadline, rule: Int
    let side, app, model, session, host: String
}
struct HubState: Decodable, Equatable, Sendable {
    let config: HubConfig
    let state: String
    let pending: [Review]
}

struct HostRequest<Payload: Encodable>: Encodable {
    let id: Int
    let op: String
    let data: Payload
}
struct NoPayload: Encodable {}
// What the user can see. Paired computers answer sooner while a page is visible.
struct Watched: Encodable, Equatable {
    // False while the window is hidden, minimized or fully covered.
    let page: Bool
    // The session that is open on the visible page, by its ID in the session list.
    let session: String?
}
struct QuitRequest: Encodable { var now = false }
// The user is done with the step of a session that began then, or wants it back in the list.
struct DoneRequest: Encodable {
    let id: String
    let since: Int
}
struct UndoneRequest: Encodable { let id: String }

struct HostMessage: Decodable {
    let id: Int?
    let error, fatal: String?
    let state: HostState?
    // What every session does, without bars. Only the menu bar app gets it, while its island is on.
    let live: LiveReport?
}

extension Bundle {
    // The window and the menu bar app of one build carry the same identifier.
    var buildIdentifier: String { object(forInfoDictionaryKey: "AgentsDashBuild") as? String ?? "" }

    // The app with the window and the helper. The menu bar app is nested in its Contents/Library/LoginItems.
    static let dashboard: URL = {
        let folder = main.bundleURL.deletingLastPathComponent()
        guard folder.lastPathComponent == "LoginItems" else { return main.bundleURL }
        return (0..<3).reduce(folder) { url, _ in url.deletingLastPathComponent() }
    }()
    static var helper: URL { dashboard.appendingPathComponent("Contents/Helpers/agentsdash") }
}
