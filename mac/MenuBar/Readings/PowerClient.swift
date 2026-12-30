import Foundation

// The link to the root helper. macOS starts the helper on the first request, once the user approved it.
@MainActor
final class PowerClient {
    enum Answer: Sendable {
        case silent
        // Nil until the first sample is ready.
        case replied(ChipPower?)
    }

    private var connection: NSXPCConnection?
    private var retry = ContinuousClock.now
    private static let patience = Duration.seconds(2), pause = Duration.seconds(10)

    func read() async -> Answer {
        guard ContinuousClock.now >= retry else { return .silent }
        let link = connection ?? connect()
        let answer = await withCheckedContinuation { (continuation: CheckedContinuation<Answer, Never>) in
            let once = Once(continuation)
            let proxy = link.remoteObjectProxyWithErrorHandler { @Sendable _ in once.resume(.silent) }
            guard let service = proxy as? any PowerService else {
                once.resume(.silent)
                return
            }
            service.read { @Sendable data in
                once.resume(.replied(data.flatMap { try? JSONDecoder().decode(ChipPower.self, from: $0) }))
            }
            // A message to a helper that launchd cannot start stays queued without an error.
            Task {
                try? await Task.sleep(for: Self.patience)
                once.resume(.silent)
            }
        }
        if case .silent = answer {
            link.invalidate()
            connection = nil
            retry = .now + Self.pause
        }
        return answer
    }

    private func connect() -> NSXPCConnection {
        let next = NSXPCConnection(machServiceName: PowerIdentity.service, options: .privileged)
        next.remoteObjectInterface = NSXPCInterface(with: (any PowerService).self)
        next.resume()
        connection = next
        return next
    }
}

private final class Once<Value: Sendable>: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<Value, Never>?

    init(_ continuation: CheckedContinuation<Value, Never>) { self.continuation = continuation }

    func resume(_ value: Value) {
        lock.withLock {
            continuation?.resume(returning: value)
            continuation = nil
        }
    }
}
