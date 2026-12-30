import Foundation

// A reading of the index, taken by a query process. The resident process reports whether the
// collector is running.
struct CollectorStatus: Decodable, Sendable, Equatable {
    let active: Bool
    var sources: [Source]?
    // Changes with every new, finished or removed request at the gateway.
    var traffic: String?
}
