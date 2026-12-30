import Foundation

// The window's link to the resident process. It shows the state that process pushes, sends it
// commands, and starts it when needed. While the link is open the two end together.
@MainActor
final class HostConnection: ObservableObject {
    static let shared = HostConnection()

    @Published private(set) var state: HostState?
    // Set while no resident process answers. Nothing is collected then.
    @Published private(set) var lost = false

    private var launch: (@MainActor () async throws -> Void)?
    private var quitting: () -> Void = {}
    private var socket: HostSocket?
    private var replies = [Int: CheckedContinuation<Data, any Error>]()
    private var sent = 0
    private var following: Task<Void, Never>?
    // The resident process forgets this with the connection, so every new one repeats it.
    var watched = Watched(page: true, session: nil) {
        didSet {
            guard watched != oldValue else { return }
            Task { try? await send("watched", watched) }
        }
    }

    // Checks pass no `launch` and use a process they started themselves. `quitting` runs once
    // the resident process has begun to quit.
    func start(launch: (@MainActor () async throws -> Void)? = nil, quitting: @escaping () -> Void = {}) {
        guard following == nil else { return }
        self.launch = launch
        self.quitting = quitting
        following = Task { await follow() }
    }

    func stop() {
        following?.cancel()
        following = nil
        socket?.close()
        state = nil
        lost = false
    }

    func restart() {
        stop()
        following = Task { await follow() }
    }

    private func follow() async {
        // Start the resident process once. If it ends later, the user decides.
        var mayLaunch = launch != nil
        var patience = ContinuousClock.now
        while !Task.isCancelled {
            if let open = try? HostSocket() {
                let current = await serve(open)
                if Task.isCancelled { return }
                if state?.ending == true { return quitting() }
                if current {
                    // A newer copy of the app may be taking over.
                    mayLaunch = false
                    patience = .now + .seconds(3)
                }
            }
            if ContinuousClock.now >= patience {
                if mayLaunch {
                    mayLaunch = false
                    try? await launch?()
                    patience = .now + .seconds(10)
                } else if !lost {
                    state = nil
                    lost = true
                }
            }
            do { try await Task.sleep(for: lost ? .seconds(2) : .milliseconds(30)) } catch { return }
        }
    }

    // Follows one connection to its end. Returns false for a process from another build.
    private func serve(_ open: HostSocket) async -> Bool {
        defer {
            open.close()
            socket = nil
            let waiting = replies.values
            replies = [:]
            for reply in waiting { reply.resume(throwing: Bridge.Failure(message: "Monitoring stopped.")) }
        }
        for await line in open.lines() {
            guard let message = try? JSONDecoder().decode(HostMessage.self, from: line) else { continue }
            if let state = message.state {
                if launch != nil, state.build != Bundle.main.buildIdentifier { return false }
                if socket == nil {
                    socket = open
                    lost = false
                    Task {
                        // This alone would count as a visible page.
                        _ = try? await send("window")
                        _ = try? await send("watched", watched)
                    }
                }
                receive(state)
                if state.ending { return true }
            } else if let id = message.id, let reply = replies.removeValue(forKey: id) {
                if let error = message.error {
                    reply.resume(throwing: Bridge.Failure(message: error))
                } else {
                    reply.resume(returning: line)
                }
            }
        }
        return socket != nil
    }

    func receive(_ next: HostState) {
        if state != next { state = next }
    }

    @discardableResult
    func send(_ op: String, _ data: some Encodable = NoPayload()) async throws -> Data {
        guard let socket else { throw Bridge.Failure(message: "Monitoring is not running.") }
        sent += 1
        let id = sent
        let request = try JSONEncoder().encode(HostRequest(id: id, op: op, data: data))
        return try await withCheckedThrowingContinuation { reply in
            replies[id] = reply
            do { try socket.send(request) } catch {
                replies.removeValue(forKey: id)
                reply.resume(throwing: error)
            }
        }
    }

    // The last request before this process exits. It never holds the window for long.
    func leave(_ op: String) async {
        let timeout = Task {
            try await Task.sleep(for: .seconds(2))
            socket?.close()
        }
        _ = try? await send(op)
        timeout.cancel()
    }
}
