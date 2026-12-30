import Foundation

// The contract with the root helper. It only reads: `powermetrics` and the energy counters of processes.
@objc(AgentsDashPower)
protocol PowerService {
    // The latest `ChipPower` as JSON. Nil until the first sample after sampling starts.
    // Each call keeps sampling alive for a few more seconds.
    func read(reply: @escaping @Sendable (Data?) -> Void)
}

enum PowerIdentity {
    static let service = "local.agentsdash.power"
    static let daemon = "local.agentsdash.power.plist"
    // The menu bar app measures, so it is the only client.
    static let client = "local.agentsdash.monitor.menubar"
}
