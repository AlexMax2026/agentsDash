import Foundation

// The query process reads the index. Only the resident reports collector state.
struct CollectorStatus: Decodable, Sendable, Equatable {
    let active: Bool
    var sources: [Source]?
    // Changes with every new, finished or removed request at the gateway.
    var traffic: String?
}
