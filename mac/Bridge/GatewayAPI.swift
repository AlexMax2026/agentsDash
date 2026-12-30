import Foundation

struct GatewayStorage: Decodable, Sendable { let stored, indexBytes: Int }
struct Decision: Encodable {
    let id: Int
    let side: String
    let allow: Bool
}
struct FlowFilter: Encodable, Hashable, Sendable {
    var app = "", model = "", session = "", project = "", search = ""
    var start = 0, end = Int.max, event = 0, offset = 0
    var edges: [Int]?
    var cumulative = false
    var revision: String?
    var computer: String?
}
struct WireSeries: Decodable, Sendable {
    let count, sent, received: Int
    let values, counts: [Int]
    let charts: RangeCharts
    var computers: [Computer]?
}
struct FlowPage: Decodable, Sendable, Equatable {
    let count, sent, received, hosts, ips, linked: Int
    let records: [Flow]
}
struct Flow: Decodable, Sendable, Identifiable, Equatable {
    let providerTokens: Int?
    let id, ts, port, code, sent, received, upload, download, delivered, elapsed, event, hasUp, hasDown: Int
    let app, model, returned, session, project, run, host, ip, endpoint, response, status, detail, link,
        decisions: String
}
struct Payload: Encodable, Identifiable, Sendable {
    let id: Int
    let side: String
    var offset = 0
}
struct BodyChunk: Decodable, Sendable {
    let text: String
    let next, size: Int
}

extension Bridge {
    func hub<T: Decodable & Sendable>(_ type: T.Type, _ operation: String, _ data: Data? = nil) throws -> T {
        try JSONDecoder().decode(type, from: run(["hub", operation], input: data))
    }
}

// Only History opts into conditional reads. A page from another filter cannot
// satisfy an unchanged reply, even when both ranges happen to be empty.
struct FlowSnapshot<Value: Decodable & Sendable>: Sendable {
    private struct Reply: Decodable, Sendable {
        let revision: String
        let unchanged: Bool?
        let data: Value?
        // Told with every reply, also an unchanged one.
        let scope: ReportScope?
    }

    let filter: FlowFilter
    let revision: String
    let value: Value
    let scope: ReportScope?

    static func fetch(_ filter: FlowFilter, previous: Self?) async throws -> Self {
        var request = filter
        request.revision = previous?.filter == filter ? previous?.revision : ""
        let reply = try await Bridge.traffic.hub(Reply.self, "flows", JSONEncoder().encode(request))
        try Task.checkCancellation()
        if reply.unchanged == true, let previous, previous.filter == filter, previous.revision == reply.revision {
            return Self(filter: filter, revision: reply.revision, value: previous.value, scope: reply.scope)
        }
        guard let value = reply.data else { throw Bridge.Failure(message: "Incomplete gateway data.") }
        return Self(filter: filter, revision: reply.revision, value: value, scope: reply.scope)
    }
}
