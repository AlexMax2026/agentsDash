import Foundation

// Monitoring runs inside this process, on Rust threads. It ends with the process, so a menu bar
// icon is always present while anything is collected.
@MainActor
enum Host {
    private struct Options: Encodable { let helper, build: String }

    fileprivate static var receive: (HostMessage) -> Void = { _ in }

    static func start(helper: URL, receive: @escaping (HostMessage) -> Void) {
        self.receive = receive
        let options = json(Options(helper: helper.path, build: Bundle.main.buildIdentifier))
        agentsdash_host_start(options, deliver)
    }

    static func send(_ op: String) { send(op, NoPayload()) }
    static func send(_ op: String, _ data: some Encodable) {
        agentsdash_host_send(json(HostRequest(id: 0, op: op, data: data)))
    }

    private static func json(_ value: some Encodable) -> String {
        guard let data = try? JSONEncoder().encode(value) else { preconditionFailure("Unencodable request") }
        return String(decoding: data, as: UTF8.self)
    }
}

// Called on a background thread, one message at a time.
private func deliver(_ text: UnsafePointer<CChar>) {
    let line = Data(String(cString: text).utf8)
    guard let message = try? JSONDecoder().decode(HostMessage.self, from: line) else { return }
    DispatchQueue.main.async { MainActor.assumeIsolated { Host.receive(message) } }
}
