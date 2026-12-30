import Foundation

struct ResourceRequest: Encodable, Sendable {
    struct Listener: Encodable, Sendable, Equatable {
        let id, address: String
        let port: Int
    }
    enum Action: String, Encodable {
        case scan, storage, status, clean, stop, cleanStorage, protect, configure
    }
    let action: Action
    var ids: [String]?
    var id: String?
    var enabled: Bool?
    var prefs: ResourcePreferences?
    var restart: Bool?
    var force: Bool?
    var bindings: [Listener]?
}

struct ResourcePreferences: Codable, Equatable {
    var wake: String
    var acOnly, displaySleep: Bool
    var grace, duration: Int
    var background: Bool
    var interval: Int
    var postTask: Bool
    var idle: Int
    var browsers, devices, alerts: Bool
    var threshold, disk: Int
    var pressure: String
    var commit: Int
}

struct ResourceStatus: Decodable, Equatable {
    let working: Int
    let plugged: Bool?
    let awake: Bool
    let wakeLabel: String
    let pressure: String?
    let commit: Int?
    let alerts: [String]
    let remaining, lastCheck: Int
}

enum ResourceKind: String, Decodable, CaseIterable {
    case ready, review, protected
}

struct ResourceProcess: Decodable, Identifiable {
    let id, type, name, tool: String
    let pid: Int?
    let count: Int
    let agent, project, session: String
    let cpu: Double?
    let mb: Int
    let idle: Int?
    let kind: ResourceKind
    let reason: String
    let personal: Bool
    let device: String?
    let port: Int?
    // The same process may appear on several listener rows.
    let address: String?
    let conflict: Bool?
}

struct ResourceSnapshot: Decodable {
    struct Rank: Decodable {
        let name: String
        let mb: Int
    }
    struct Device: Decodable {
        let device, name, tool, state: String
        let process: String?
    }
    struct Runtime: Decodable {
        let os, image, volume: String
        let mb: Int
        let mounted: Bool?
        let states: [String]
    }
    struct History: Decodable {
        let time: Int
        let title, detail: String
    }
    let scanned: Int
    let rows, ports: [ResourceProcess]
    let ranks: [Rank]
    let total, available, diskFree, diskTotal: Int?
    let devices: [Device]
    let runtimes: [Runtime]
    let prefs: ResourcePreferences
    var status: ResourceStatus
    let eligible: [String]
    var history: [History]
    let warnings: [String]
    let message: String
}

struct ResourceInventory: Decodable {
    struct Item: Decodable, Identifiable {
        let id, type, name, project, path: String
        let mb, days: Int
        let kind: ResourceKind
        let reason: String
    }
    struct Finding: Decodable, Identifiable {
        let id, title, name, project, path, advice: String
    }
    let rows: [Item]
    let findings: [Finding]
    let history: [ResourceSnapshot.History]?
    let warnings: [String]
    let message: String
    let diskFree, diskTotal: Int?
}

enum ResourceResponse: Sendable {
    case snapshot(ResourceSnapshot)
    case storage(ResourceInventory)
    case status(ResourceStatus)

    static func decode(_ data: Data, action: ResourceRequest.Action) throws -> Self {
        let decoder = JSONDecoder()
        switch action {
        case .storage, .cleanStorage: return .storage(try decoder.decode(ResourceInventory.self, from: data))
        case .status: return .status(try decoder.decode(ResourceStatus.self, from: data))
        default: return .snapshot(try decoder.decode(ResourceSnapshot.self, from: data))
        }
    }
}

extension Bridge {
    func optimize(_ request: ResourceRequest) throws -> ResourceResponse {
        let data = try run(["optimize", jsonArg(request)])
        return try ResourceResponse.decode(data, action: request.action)
    }
}
