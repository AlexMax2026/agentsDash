struct EvalConfig: Codable, Equatable, Sendable {
    var entry = "Direct API", provider = "", origin = "", model = "", client = ""
    var context = "Fixed", tools = "None", tier = "Dubias", apiProtocol = "Chat"
    var temperature: Double?
    var effort: String?
    var repeats = 25, requests = 3, tokens = 12000, timeout = 60, rounds = 1, interval = 0
    var image = false, details = false
    var inputPrice, outputPrice, usd: Double?
    var usesPublicBank: Bool { tier == "Dubias" }
    var allowsVision: Bool { tier == "Standard" || tier == "Deep" }
    // Clients that run a test under the sign-in they already have.
    static let clients = ["Claude Code", "Codex CLI"]
    var signedIn: Bool { Self.clients.contains(entry) }
    var route: String {
        [provider, origin, apiProtocol, effort.map { $0.capitalized + " effort" } ?? ""]
            .filter { !$0.isEmpty }.joined(separator: " · ")
    }
    enum CodingKeys: String, CodingKey {
        case entry, provider, origin, model, client, context, tools, tier
        case apiProtocol = "protocol"
        case temperature, effort, repeats, requests, tokens, timeout, rounds, interval, image, details
        case inputPrice, outputPrice, usd
    }
}
struct EvalMethod {
    let name, calls, summary, icon: String
    let requests, tokens: Int
    // Standard and Deep compare exact token counts, which a client's own instructions would change.
    var needsDirect = false

    static let all = [
        EvalMethod(name: "Dubias", calls: "3", summary: "Rank models using public fingerprints",
                   icon: "books.vertical", requests: 3, tokens: 12000),
        EvalMethod(name: "Quick", calls: "4", summary: "Compare number patterns with your baseline",
                   icon: "bolt", requests: 4, tokens: 12000),
        EvalMethod(name: "Standard", calls: "24–26", summary: "Add token counts and task accuracy",
                   icon: "slider.horizontal.3", requests: 40, tokens: 64000, needsDirect: true),
        EvalMethod(name: "Deep", calls: "224–490", summary: "Test for changes in short answers",
                   icon: "waveform.path.ecg", requests: 500, tokens: 180000, needsDirect: true),
    ]
}
struct EvalClients: Decodable, Sendable {
    struct Client: Decodable, Equatable, Sendable {
        let entry: String
        let version: String?
        let models: [Model]
    }
    struct Model: Decodable, Equatable, Identifiable, Sendable {
        let id: String
        // Whether the public bank holds samples of this model. Unknown for a typed ID.
        let isPublic: Bool?
        enum CodingKeys: String, CodingKey {
            case id
            case isPublic = "public"
        }
    }
    let clients: [Client]
}
struct EvalRequest: Encodable, Equatable, Sendable {
    var config: EvalConfig?
    var id, holdout, parent: Int?
    // A run of another computer. Its number there says nothing here.
    var sharedId: String?
    var ticket, key: String?
    var confirm, unknownPrice, trusted: Bool?
    var search: String?
    var start, end, offset: Int?
    var mode: String?
    var days: Int?
    var expected: String?
    var seen: [String]?
}
struct EvalPreview: Decodable, Sendable {
    let config: EvalConfig
    let ticket, deck, scorer, target: String
    let requests, input, output, tokens, scheduledRequests, scheduledTokens: Int
    let price, scheduledPrice: Double?
    let fits: Bool
    let dubiasIncludesModel: Bool?
    let probes: [String]
}
struct EvalRun: Decodable, Equatable, Identifiable, Sendable {
    let id, job, started, parent, valid, pruned, sent, received, usable: Int
    let finished, latency, baseline, referenceVersion: Int?
    var count, unknown: Int
    var tokens: Int?
    let config: EvalConfig
    let state, scope, status, route: String
    let distance, cost: Double?
    var publicLeader: String?
    var publicRank: Int?
    var sharedId: String?
    var asOf: Int?
    var origin: SessionOrigin?

    // Run numbers are local to a library. Never address a remote result by its number here.
    var readOnly: Bool { origin?.here == false || (origin == nil && sharedId != nil) }
    var libraryID: String { sharedId ?? ((origin?.id ?? "local") + "/" + String(id)) }
    var runLabel: String { readOnly ? "Shared" : "#\(id)" }
    var ownerLabel: String { origin.map { $0.name + " · " } ?? "" }
}
struct EvalIndex: Decodable, Equatable, Sendable {
    struct Job: Decodable, Equatable, Identifiable, Sendable {
        let id, remaining, checked, next, planned, unknown: Int
        let run, tokens: Int?
        let config: EvalConfig
        let state: String
        let reason: String?
        var isTerminal: Bool { !["Active", "Paused", "Cancelling"].contains(state) }
    }
    struct Baseline: Decodable, Equatable, Identifiable, Sendable {
        let id, source, holdout, trusted, created: Int
        let scope, model: String
        let threshold, calibration: Double
        let needsRecalibration: Int?
        let thresholds: [String: Double]?
        // Only of a reference that another computer has.
        var origin: SessionOrigin?
    }
    var runs: [EvalRun]
    var jobs: [Job]
    let baselines: [Baseline]
    var sharedBaselines: [Baseline]?
    let days: Int
    let client, deck: String
    var dubiasModels: Int?

    // Only the live counters can change without a new run, a completion or a schedule change.
    func applying(_ progress: [Job]) -> EvalIndex? {
        guard jobs.elementsEqual(progress, by: {
            $0.id == $1.id && $0.run == $1.run && $0.remaining == $1.remaining && $0.state == $1.state
        }) else { return nil }
        var result = self
        result.jobs = progress
        for i in runs.indices where !runs[i].readOnly && runs[i].finished == nil {
            guard let job = progress.first(where: { $0.run == runs[i].id }) else { return nil }
            result.runs[i].count = job.checked
            result.runs[i].unknown = job.unknown
            result.runs[i].tokens = job.tokens
        }
        return result
    }
}

struct EvalProgress: Decodable, Sendable {
    let jobs: [EvalIndex.Job]
}

struct EvalProfile: Decodable, Sendable {
    struct Part: Decodable, Sendable {
        let n, failed: Int
        let latency: Int?
        let values: [Double]
    }
    let count, valid, singleToken: Int
    let usable: Bool
    let reasons, returned, fingerprints: [String: Int]
    let stability: Double?
    let parts: [String: Part]
}
struct EvalResult: Decodable, Sendable {
    struct Candidate: Decodable, Sendable {
        struct Distance: Decodable, Sendable {
            let total: Double
            let items: [String: Double]
            let families: [String: Double]?
        }
        let model: String
        let baseline: Int
        let threshold: Double
        let thresholds: [String: Double]?
        let trusted, matched: Bool
        let distance: Distance
    }
    struct Reference: Decodable, Identifiable, Sendable {
        let id, source, holdout: Int
        let model: String
        let trusted: Bool
        let threshold: Double
        let thresholds: [String: Double]?
    }
    struct PublicRanking: Decodable, Sendable {
        struct Entry: Decodable, Sendable {
            let model, family: String
            let score: Double
        }
        let models: Int
        let builtAt, method, license: String
        let requestedRank: Int?
        let top: [Entry]
        let reason: String?
    }
    struct Equality: Decodable, Sendable {
        let source, baseline, prompts, current, reference, permutations: Int
        let mmdSquared, pValue, alpha: Double
        let detected: Bool
    }
    let dubias: PublicRanking?
    let equality: Equality?
    let status, scorer, deck, route: String
    let referenceVersion: Int
    let onset, recovery, baseline: Int?
    let distance: Double?
    let profile: EvalProfile
    let candidates: [Candidate]
    let references: [Reference]
    let choices: [String: String]?
    let findings: [String]
}
struct EvalDetail: Decodable, Sendable {
    struct Version: Decodable, Identifiable, Sendable {
        let id, created: Int
        let result: EvalResult
    }
    struct Holdout: Decodable, Identifiable, Sendable {
        let id, started: Int
    }
    struct Sample: Decodable, Sendable {
        let probe, state, returned, fingerprint, ip: String
        let input, output, firstMs, cached, written: Int?
        let elapsed, code, sent, received: Int
        let detail: String?
    }
    struct Point: Decodable, Identifiable, Sendable {
        let id, started, version, valid: Int
        let status, route: String
        let distance: Double?
        let latency: Int?
    }
    struct Validation: Decodable, Sendable {
        let expected: String?
        let training: Bool
        let total, falseAlerts, same, misses, other, unknown, outside: Int
        let outsideMatches: Int?
    }
    let run: EvalRun
    let reports: [Version]
    let holdouts: [Holdout]
    let samples: [Sample]
    let trend: [Point]
    let validation: Validation
    let groups: [String: Int]
    let unknown: Int
    let mixed: Bool
}
