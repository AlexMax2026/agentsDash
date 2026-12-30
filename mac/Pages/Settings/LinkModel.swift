import SwiftUI

struct LinkStatements: Decodable, Equatable {
    typealias Peer = HostState.Connection.Peer

    let peers: [Peer]
    let liveWords: Bool?
    let name: String?
    let backup: HostState.Connection.Backup

    // One choice for all computers, so another pairing starts with the current one. The first pairing proposes it.
    var sharesSteps: Bool { liveWords ?? peers.isEmpty }
}

struct LinkContact: Decodable, Equatable {
    let began, ended, rowsIn, rowsOut: Int
    let result: String

    var note: String {
        switch result {
        case "equal": "The two copies match."
        case "offline": "No reply. Your saved history is still available."
        case "progress": "Transfer in progress."
        default: result
        }
    }
}

struct PairingCode: Decodable {
    let code: String
    let expires: Int

    static func clean(_ input: String) -> String {
        input.filter { !$0.isWhitespace && $0 != "-" }.uppercased()
            .replacingOccurrences(of: "O", with: "0")
            .replacingOccurrences(of: "I", with: "1")
            .replacingOccurrences(of: "L", with: "1")
    }

    static func issue(_ clean: String) -> String? {
        if clean.contains(where: { !"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains($0) }) {
            return "Use letters and digits, excluding U."
        }
        if clean.count > 32 { return "The code is too long." }
        return clean.count == 32 ? nil : "\(clean.count) of 32 characters"
    }

    func countdown(at now: Int) -> String? {
        guard now < expires else { return nil }
        let seconds = (expires - now + 999) / 1000
        return String(format: "Expires in %d:%02d", seconds / 60, seconds % 60)
    }
}

struct BackupRequest: Encodable {
    let action: String
    var path: String?
    var time: Int?
}

@MainActor
final class LinkModel: ObservableObject {
    private struct Reply<Value: Decodable>: Decodable { let result: Value }
    private struct Code: Encodable { let code: String; var liveWords: Bool? }
    private struct Removal: Encodable { let id: [UInt8]; let discard: Bool }

    @Published private(set) var status: LinkStatements?
    @Published private(set) var busy = false
    @Published var problem: String?
    @Published var message: String?
    // Nil while no page reads the one history of all computers.
    @Published private(set) var history: HistoryStatus?
    private let send: @MainActor (String, any Encodable) async throws -> Data
    private let readHistory: @MainActor () async throws -> HistoryStatus?
    private var revision = 0

    init(
        send: @escaping @MainActor (String, any Encodable) async throws -> Data,
        history: @escaping @MainActor () async throws -> HistoryStatus? = { nil }
    ) {
        self.send = send
        readHistory = history
    }

    func entry(of peer: LinkStatements.Peer) -> HistoryStatus.Entry? {
        let id = peer.book.map { String(format: "%02x", $0) }.joined()
        return history?.computers.first { $0.id == id }
    }
    var unpaired: [HistoryStatus.Entry] {
        let paired = Set(status?.peers.compactMap { entry(of: $0)?.id } ?? [])
        return history?.computers.filter { !$0.here && !paired.contains($0.id) } ?? []
    }

    private func read<T: Decodable>(_ op: String, _ data: some Encodable = NoPayload()) async throws -> T {
        let line = try await send(op, data)
        return try JSONDecoder().decode(Reply<T>.self, from: line).result
    }

    func refresh() async {
        revision += 1
        let request = revision
        do {
            let next: LinkStatements = try await read("link-statements")
            guard request == revision && !Task.isCancelled else { return }
            if status != next { status = next }
            let statement = try await readHistory()
            guard request == revision && !Task.isCancelled else { return }
            if history != statement { history = statement }
        } catch {
            if request == revision && !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    // A progress update should never trigger a fresh query for every contact on every peer.
    func receive(_ next: HostState.Connection) {
        guard let peers = next.peers, let backup = next.backup else { return }
        revision += 1
        status = LinkStatements(peers: peers, liveWords: next.liveWords, name: next.name, backup: backup)
    }

    func contacts(_ peer: LinkStatements.Peer) async throws -> [LinkContact] {
        try await read("link-contacts", ["id": peer.id])
    }

    // Only the sheet holds the displayed code. It cancels the invitation when it leaves.
    func show() async throws -> PairingCode { try await read("link-show") }
    func cancel() async throws { _ = try await send("link-cancel", NoPayload()) }

    func connect(_ code: String, live: Bool) async throws {
        // Never include a pairing request or a diagnostic that could echo the code in a general alert.
        let valid: Bool? = try? await read("link-check", Code(code: code))
        guard valid == true else { throw Bridge.Failure(message: "Check the code and try again.") }
        do { _ = try await send("link-type", Code(code: code, liveWords: live)) }
        catch { throw Bridge.Failure(message: "Could not connect. Check the network and ask for a new code.") }
    }

    func remove(_ peer: LinkStatements.Peer, discard: Bool) async throws {
        _ = try await send("link-remove", Removal(id: peer.id, discard: discard))
    }

    func changeSharing(_ enabled: Bool) async throws {
        _ = try await send("link-live-words", ["enabled": enabled])
    }

    func sync() async throws { _ = try await send("link-sync", NoPayload()) }
    func backup(_ request: BackupRequest) async throws { _ = try await send("link-backup", request) }

    func perform(_ success: String? = nil, action: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        problem = nil
        message = nil
        Task {
            defer { busy = false }
            do {
                try await action()
                message = success
                await refresh()
            } catch { problem = error.localizedDescription }
        }
    }
}
