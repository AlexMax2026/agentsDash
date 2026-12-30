import SwiftUI

enum ResourceTab: String, CaseIterable {
    case processes = "Processes", storage = "Storage", ports = "Ports", automation = "Automation"
}

enum ResourceSheet: Identifiable {
    case history, warnings, preview, simulators, runtimes, review(ResourceReview)

    var id: String {
        switch self {
        case .history: "Cleanup history"
        case .warnings: "Scan details"
        case .preview: "Automatic cleanup preview"
        case .simulators, .runtimes: "iOS Simulators"
        case .review(let review): review.title
        }
    }
}

@MainActor
final class ResourceNotices: ObservableObject {
    @Published var alerts: [String] = []
}

@MainActor
final class ResourceStore: ObservableObject {
    typealias Client = @Sendable (ResourceRequest) async throws -> ResourceResponse
    private let client: Client

    @Published private(set) var snapshot: ResourceSnapshot?
    @Published private(set) var inventory: ResourceInventory?
    @Published private(set) var tab: ResourceTab = .processes
    @Published private(set) var busy = false
    @Published var issue: String?
    @Published var sheet: ResourceSheet?
    @Published var focus: String?
    @Published var reviewed: Set<String> = []
    private(set) var storageTime: Int?
    private(set) var dataVersion = 0
    let notices = ResourceNotices()
    private var polling = false
    private var present = true
    private var processDue = true
    private var storageDue = true
    private var lastScan, lastStorage, lastStatus: ContinuousClock.Instant?
    private var release: Task<Void, Never>?
    private let reuse: Duration = .seconds(30)

    init(client: Client? = nil) {
        let helper = Bridge()
        self.client = client ?? { try await helper.optimize($0) }
    }

    var scanned: Int? { tab == .storage ? storageTime : snapshot?.scanned }
    var warnings: [String] {
        (snapshot?.warnings ?? []) + (tab == .storage ? (inventory?.warnings ?? []) : [])
    }
    var message: String? { tab == .storage ? inventory?.message : snapshot?.message }

    // A visit is a navigation, not a focus change or a new collector revision.
    func beginVisit(at now: ContinuousClock.Instant = .now) {
        present = true
        release?.cancel()
        release = nil
        processDue = snapshot == nil || (lastScan.map { now - $0 >= reuse } ?? true)
        storageDue = inventory == nil || (lastStorage.map { now - $0 >= reuse } ?? true)
    }

    func leavePage() {
        present = false
        if sheet != nil { sheet = nil }
        releaseWhenIdle()
    }

    private func releaseWhenIdle() {
        guard !present, !busy else { return }
        release?.cancel()
        release = Task { [weak self, reuse] in
            do { try await Task.sleep(for: reuse) } catch { return }
            guard let self, !present, !busy else { return }
            snapshot = nil
            inventory = nil
            storageTime = nil
            lastStatus = nil
        }
    }

    func load(force: Bool) async {
        guard present, !Task.isCancelled, !busy else { return }
        if tab == .storage, snapshot != nil {
            if force || storageDue { await perform(.init(action: .storage)) }
        } else if force || processDue {
            await perform(.init(action: .scan, force: force ? true : nil))
        } else if tab == .automation, !polling, snapshot != nil {
            if let lastStatus, ContinuousClock.now - lastStatus < reuse { return }
            polling = true
            defer { polling = false }
            let version = dataVersion
            do {
                if case .status(let status) = try await client(.init(action: .status)),
                    !Task.isCancelled, present, !busy, version == dataVersion, tab == .automation {
                    lastStatus = .now
                    if snapshot?.status != status { snapshot?.status = status }
                    if notices.alerts != status.alerts { notices.alerts = status.alerts }
                }
            } catch {
                if !Task.isCancelled, present, !busy, version == dataVersion, tab == .automation {
                    issue = error.localizedDescription
                }
            }
        }
    }

    func open(_ target: ResourceTab, focus id: String? = nil) {
        guard !busy else { return }
        if sheet != nil { sheet = nil }
        if focus != id { focus = id }
        if tab != target { tab = target }
        if target == .storage, snapshot != nil {
            if inventory == nil || storageDue { start(.init(action: .storage)) }
        } else if processDue {
            start(.init(action: .scan))
        }
    }

    func showHistory() {
        sheet = .history
    }

    func scan() {
        if tab == .storage, snapshot != nil { start(.init(action: .storage)) }
        else { start(.init(action: .scan, force: true)) }
    }

    func protect(_ row: ResourceProcess) {
        guard row.personal || row.kind != .protected else { return }
        start(.init(action: .protect, id: row.id, enabled: !row.personal))
    }

    func configure(_ prefs: ResourcePreferences, restart: Bool = false) {
        guard let snapshot, restart || snapshot.prefs != prefs else { return }
        start(.init(action: .configure, prefs: prefs, restart: restart))
    }

    func confirm(_ review: ResourceReview) {
        guard !review.rows.isEmpty else { return }
        sheet = nil
        start(review.request)
    }

    // User commands survive a page switch. The helper rechecks each identity and its current activity.
    private func start(_ request: ResourceRequest) {
        guard !busy else { return }
        busy = true
        Task { await perform(request) }
    }

    private func perform(_ request: ResourceRequest) async {
        if !busy { busy = true }
        defer {
            busy = false
            releaseWhenIdle()
        }
        if issue != nil { issue = nil }
        // A failed read can be retried manually or on the next visit, without a timer retry loop.
        if request.action == .scan { processDue = false }
        if request.action == .storage { storageDue = false }
        do {
            try await read(request)
            // A cold start or retry on Storage needs both reports. Never chain work for a departed view.
            if request.action == .scan, !Task.isCancelled, present, tab == .storage, snapshot != nil, storageDue {
                storageDue = false
                try await read(.init(action: .storage))
            }
        } catch {
            issue = error.localizedDescription
        }
    }

    private func read(_ request: ResourceRequest) async throws {
        switch try await client(request) {
        case .snapshot(let value):
            dataVersion += 1
            if request.action == .scan || request.action == .clean || request.action == .stop {
                processDue = false
                lastScan = .now
            }
            lastStatus = nil
            if notices.alerts != value.status.alerts { notices.alerts = value.status.alerts }
            snapshot = value
        case .storage(let value):
            dataVersion += 1
            storageDue = false
            lastStorage = .now
            if let history = value.history { snapshot?.history = history }
            storageTime = Int(Date.now.timeIntervalSince1970)
            inventory = value
        case .status(let value):
            snapshot?.status = value
        }
    }
}

protocol ResourceItem: Identifiable where ID == String {
    var name: String { get }
    var mb: Int { get }
    var kind: ResourceKind { get }
    var selectable: Bool { get }
    var summary: String { get }
}

extension ResourceProcess: ResourceItem {
    var selectable: Bool { kind == .ready && !personal }
    var summary: String {
        let identity = device ?? pid.map { "PID \($0)" } ?? ""
        return [project, identity, port.map { "Port \($0)" } ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")
    }
    var key: String { "\(id) / \(address ?? "") / \(port ?? 0)" }
    var idleLabel: String { idle.map(minutes) ?? "—" }
    var cpuLabel: String { cpu.map { $0.formatted(.number.precision(.fractionLength(0...1))) + "%" } ?? "—" }
    func matches(_ query: String) -> Bool {
        query.isEmpty || [name, tool, agent, project, session, summary, address ?? ""].contains {
            $0.localizedCaseInsensitiveContains(query)
        }
    }
}

extension ResourceInventory.Item: ResourceItem {
    var selectable: Bool { kind == .ready }
    var summary: String { path }
}

struct ResourceReview {
    struct Row: Identifiable {
        let id, name, detail: String
        let mb: Int
    }
    let action: ResourceRequest.Action
    let rows: [Row]
    let bindings: [ResourceRequest.Listener]?

    init<Item: ResourceItem>(
        _ action: ResourceRequest.Action, visible: [Item], selected: Set<String>, ports: [ResourceProcess] = []
    ) {
        self.action = action
        // A server may hold several ports. A cleanup must list and address it only once.
        var seen: Set<String> = []
        rows = visible.compactMap { item in
            guard item.selectable, selected.contains(item.id), seen.insert(item.id).inserted else { return nil }
            return Row(id: item.id, name: item.name, detail: item.summary, mb: item.mb)
        }
        // Freeze every binding of the reviewed process, including sockets outside the filter.
        if action == .stop, !seen.isEmpty {
            bindings = ports.compactMap { row in
                guard seen.contains(row.id), let address = row.address, let port = row.port else { return nil }
                return ResourceRequest.Listener(id: row.id, address: address, port: port)
            }
        } else {
            bindings = nil
        }
    }

    var request: ResourceRequest { .init(action: action, ids: rows.map(\.id), bindings: bindings) }
    var mb: Int { rows.reduce(0) { $0 + $1.mb } }
    var verb: String { action == .stop ? "Stop" : "Clean" }
    var title: String {
        let unit = action == .cleanStorage ? "item" : action == .stop ? "service" : "group"
        return "\(verb) \(countLabel(rows.count, unit))?"
    }
    var explanation: String {
        switch action {
        case .cleanStorage:
            "Permanently remove the selected generated files. Builds may need to recreate them."
        case .stop:
            "Stop the listed processes. All ports held by each process will close, including ports outside the current filter."
        default:
            "Close the selected processes and shut down selected simulators. Simulator data is retained. Released memory may vary."
        }
    }
}
