import Foundation

struct MacRequest: Encodable { let after: Int }

// The last hour of this Mac. The resident process keeps it, so it is complete when the window opens.
@MainActor
final class MacStore: ObservableObject {
    @Published private(set) var readings = [MacReading]()

    private struct Reply: Decodable {
        struct Result: Decodable { let readings: [MacReading] }
        let result: Result
    }

    // Ask for the new readings while the page or the settings are visible.
    func follow(_ host: HostConnection) async {
        while !Task.isCancelled {
            if let line = try? await host.send("mac", MacRequest(after: readings.last?.time ?? 0)),
                let reply = try? JSONDecoder().decode(Reply.self, from: line)
            {
                guard !Task.isCancelled else { return }
                receive(reply.result.readings)
            }
            try? await Task.sleep(for: .seconds(readings.isEmpty ? 1 : 5))
        }
    }

    func receive(_ new: [MacReading]) {
        if !new.isEmpty { readings = (readings + new).suffix(MacHour.kept) }
    }
}
