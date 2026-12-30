import SwiftUI
import UniformTypeIdentifiers

private struct EvalReceipt: Decodable { let id: Int? }

struct EvalPoll: Equatable {
    private let due: Int?
    private let idleDelay: Int

    init?(_ entries: [EvalIndex.Job]) {
        let jobs = entries.filter { !$0.isTerminal }
        guard !jobs.isEmpty else { return nil }
        // Pause stops the next request. A previously reserved request can still finish.
        let pending = jobs.contains { $0.state == "Paused" && $0.run != nil && $0.unknown > 0 }
        idleDelay = pending ? 5_000 : 30_000
        due = jobs.compactMap { job -> Int? in
            if job.state == "Paused" { return nil }
            if job.state == "Cancelling" || job.run != nil { return 0 }
            return job.next
        }.min()
    }

    // Periodically recheck idle schedules for external controls and worker recovery.
    func delay(now: Int) -> Int {
        guard let due else { return idleDelay }
        return min(idleDelay, max(1_000, due - now))
    }
}

@MainActor
final class EvalStore: ObservableObject {
    enum Sheet: String, Identifiable {
        case review, report, management
        var id: String { rawValue }
    }
    @Published var index: EvalIndex?
    // One per model in the review. A started test leaves the list.
    @Published var previews: [EvalPreview] = []
    @Published var detail: EvalDetail?
    @Published var sheet: Sheet?
    @Published var form = EvalConfig()
    @Published var parent: Int?
    @Published var clients: [EvalClients.Client]?
    @Published private var picks: [String: [String]] = [:]
    @Published var busy = false
    @Published var issue = ""
    struct LibraryFilter: Equatable {
        var search = ""
        var range = false
        var from = Date().days(-29)
        var through = Date()
    }
    @Published var filter = LibraryFilter() {
        didSet {
            if filter != oldValue && offset != 0 { offset = 0 }
            if filter.range != oldValue.range || filter.from != oldValue.from || filter.through != oldValue.through {
                let dates = filter.range ? [filter.from, filter.through] : []
                defaults?.set(dates, forKey: ViewSelection.libraryDates)
            }
        }
    }
    @Published var offset = 0
    private let defaults: UserDefaults?
    @Published var tab = "Observed" {
        didSet { defaults?.set(tab, forKey: ViewSelection.fingerprintTab) }
    }
    private let engine = Bridge.evaluations
    private let host: HostConnection
    private var revision = 0
    private var loadedQuery: EvalRequest?
    private var loading = false
    init(defaults: UserDefaults? = nil, host: HostConnection = .shared) {
        self.defaults = defaults
        self.host = host
        if let saved = defaults?.string(forKey: ViewSelection.fingerprintTab),
            ["Observed", "Evaluate", "Library"].contains(saved) {
            tab = saved
        }
        if let dates = defaults?.array(forKey: ViewSelection.libraryDates) as? [Date],
            dates.count == 2, dates[0] <= dates[1], dates[1] <= Date() {
            filter = LibraryFilter(range: true, from: dates[0], through: dates[1])
        }
    }
    private func query(_ id: Int? = nil) -> EvalRequest {
        let cal = Calendar.current
        let start = filter.range ? cal.startOfDay(for: filter.from).ms : nil
        let end = filter.range ? cal.startOfDay(for: filter.through.days(1)).ms : nil
        return EvalRequest(id: id, search: filter.search, start: start, end: end, offset: offset)
    }
    var needsReload: Bool { loadedQuery != query() }
    func reload() async {
        guard !Task.isCancelled else { return }
        revision += 1
        let requestID = revision
        let request = query()
        loading = true
        defer { if revision == requestID { loading = false } }
        do {
            let result = try await engine.eval(EvalIndex.self, "list", request)
            guard !Task.isCancelled, revision == requestID, request == query() else { return }
            loadedQuery = request
            if index != result { index = result }
            if form.client.isEmpty && form.entry == "Direct API" { form.client = result.client }
        } catch {
            guard !Task.isCancelled, revision == requestID, request == query() else { return }
            if issue != error.localizedDescription { issue = error.localizedDescription }
        }
    }
    func pollJobs() async {
        guard !Task.isCancelled, !busy, !loading, let index, EvalPoll(index.jobs) != nil else { return }
        let requestID = revision
        do {
            let result = try await engine.eval(EvalProgress.self, "jobs", EvalRequest())
            guard !Task.isCancelled, !busy, requestID == revision, result.jobs != index.jobs else { return }
            if let updated = index.applying(result.jobs) {
                self.index = updated
            } else {
                await reload()
            }
        } catch {
            guard !Task.isCancelled, !busy, requestID == revision else { return }
            if issue != error.localizedDescription { issue = error.localizedDescription }
        }
    }
    func perform(_ action: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        issue = ""
        Task {
            defer { busy = false }
            do { try await action() } catch { issue = error.localizedDescription }
        }
    }
    var client: EvalClients.Client? { clients?.first { $0.entry == form.entry } }
    var picked: [String] {
        get { picks[form.entry] ?? [] }
        set { picks[form.entry] = newValue }
    }
    var canReview: Bool {
        form.signedIn ? client?.version != nil && !picked.isEmpty : form.entry == "Direct API"
    }
    // Signed-in clients set their own sampling and prices.
    var tests: [EvalConfig] {
        guard form.signedIn else { return [form] }
        return picked.map { model in
            var config = form
            config.model = model
            config.temperature = nil
            config.inputPrice = nil
            config.outputPrice = nil
            config.usd = nil
            return config
        }
    }
    func loadClients(_ m: AppState) async {
        if m.options.isEmpty { await m.catalog() }
        let seen = Set(m.options.map(\.model)).sorted()
        do {
            clients = try await engine.eval(EvalClients.self, "clients", EvalRequest(seen: seen)).clients
        } catch {
            clients = []
            issue = error.localizedDescription
        }
        let blank = [form.model, form.origin, form.provider].allSatisfy(\.isEmpty)
        if blank, parent == nil, form.entry == "Direct API",
            let ready = clients?.first(where: { $0.version != nil }) {
            choose(entry: ready.entry)
        }
    }
    func choose(entry: String) {
        form.entry = entry
        form.client = entry == "Direct API" ? index?.client ?? "" : ""
        form.context = "Fixed"
        form.tools = "None"
        form.rounds = 1
        form.interval = 0
        // A low effort keeps a test short. A client also needs time to start.
        form.effort = form.signedIn ? "low" : nil
        form.timeout = form.signedIn ? 180 : 60
        choose(tier: form.signedIn && form.allowsVision ? "Dubias" : form.tier)
    }
    func choose(tier: String) {
        guard let method = EvalMethod.all.first(where: { $0.name == tier }) else { return }
        form.tier = tier
        form.requests = method.requests
        // A client adds its own instructions to every call.
        form.tokens = form.signedIn ? 40000 : method.tokens
        if !form.allowsVision { form.image = false }
    }
    func review() {
        let configs = tests
        perform { [self] in
            var loaded = [EvalPreview]()
            for config in configs {
                loaded.append(try await engine.eval(EvalPreview.self, "preview", EvalRequest(config: config)))
            }
            previews = loaded
            sheet = .review
        }
    }
    func submit(key: String, unknownPrice: Bool) {
        perform { [self] in
            do {
                while let p = previews.first {
                    let q = EvalRequest(
                        config: p.config, parent: parent, ticket: p.ticket, key: key,
                        confirm: true, unknownPrice: unknownPrice)
                    try await host.send("start-evaluation", q)
                    previews.removeFirst()
                }
            } catch {
                // Show the tests that did start. A retry covers only the ones left.
                await reload()
                throw error
            }
            sheet = nil
            parent = nil
            showAll()
            await reload()
        }
    }
    func showAll() {
        filter.search = ""
        filter.range = false
        if offset != 0 { offset = 0 }
        tab = "Library"
    }
    // Targets a model from another page while preserving any user-entered API origin and other settings.
    func prepare(_ model: String) {
        let entry: String? = switch ModelFamily(model: model) {
        case .claude: "Claude Code"
        case .gpt: "Codex CLI"
        default: nil
        }
        let missing = clients?.contains { $0.entry == entry && $0.version == nil } == true
        let target = missing ? "Direct API" : entry ?? "Direct API"
        parent = nil
        if form.origin.isEmpty && form.entry != target { choose(entry: target) }
        form.model = model
        if form.signedIn { picked = [model] }
        tab = "Evaluate"
    }
    // The last finished run of one model, whatever the Library filters show.
    func latestRun(of model: String) async throws -> EvalRun? {
        try await engine.eval(EvalIndex.self, "list", EvalRequest(search: model)).runs
            .first { $0.config.model == model && $0.finished != nil }
    }
    func retest(_ r: EvalRun) {
        form = r.config
        form.rounds = 1
        form.interval = 0
        form.details = false
        // An updated client changes the conditions, so its tests stand alone.
        parent = r.config.signedIn ? nil : r.id
        if r.config.signedIn { picked = [r.config.model] }
        sheet = nil
        tab = "Evaluate"
    }
    private func request(_ run: EvalRun) -> EvalRequest {
        var q = query(run.readOnly ? nil : run.id)
        if run.readOnly { q.sharedId = run.sharedId }
        return q
    }
    func open(_ run: EvalRun) { open(request(run)) }
    func open(_ id: Int) { open(query(id)) }
    private func open(_ q: EvalRequest) {
        perform { [self] in
            detail = try await engine.eval(EvalDetail.self, "report", q)
            sheet = .report
        }
    }
    // Only the resident process may change a scheduled job.
    func schedule(_ op: String, job: Int) {
        perform { [self] in
            try await host.send(op + "-evaluation", EvalRequest(id: job))
            await reload()
        }
    }
    func change(_ op: String, _ q: EvalRequest) {
        perform { [self] in
            _ = try await engine.eval(EvalReceipt.self, op, q)
            if sheet == .report, let run = detail?.run {
                detail = try await engine.eval(EvalDetail.self, "report", request(run))
            } else if sheet == .management {
                sheet = nil
            }
            await reload()
        }
    }
    func save(_ run: EvalRun? = nil) {
        let q = run.map { $0.readOnly ? EvalRequest(sharedId: $0.sharedId) : EvalRequest(id: $0.id) } ?? EvalRequest(config: form)
        perform { [self] in
            let data = try await engine.evaluation(run == nil ? "deck" : "export", q)
            let panel = NSSavePanel()
            panel.allowedContentTypes = [.json]
            panel.nameFieldStringValue = run.map { "agentsDash-run-\($0.readOnly ? "shared" : String($0.id)).json" } ?? "agentsDash-deck.json"
            if panel.runModal() == .OK, let url = panel.url { try data.write(to: url, options: .atomic) }
        }
    }
    func loadFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        perform { [self] in
            let handle = try FileHandle(forReadingFrom: url)
            defer { try? handle.close() }
            let limit = 8 * 1024 * 1024
            let file = try handle.read(upToCount: limit + 1) ?? Data()
            guard file.count <= limit else {
                throw Bridge.Failure(message: "Evaluation input exceeds the 8 MiB limit.")
            }
            _ = try await engine.eval(EvalReceipt.self, "import", EvalRequest(), file: file)
            showAll()
            await reload()
        }
    }
}
