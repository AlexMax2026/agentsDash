import Combine
import Foundation

// The time of the last read on screen, apart from AppState, so that a refresh without news draws
// only what shows it.
@MainActor
final class RefreshTime: ObservableObject {
    @Published var date = Date()
    // Up to when the numbers of that time are complete. It moves with most reads, like the time.
    @Published var scope: ReportScope?
    // The same for the gateway part of History, which has an answer of its own.
    @Published var traffic: ReportScope?
}

@MainActor
final class AppState: ObservableObject {
    @Published private(set) var annualYear: Int?
    var availablePages: [Page] { Page.allCases.filter { $0 != .annual || annualYear != nil } }

    func checkAnnualWindow(at date: Date = Date()) {
        let next = Page.annualYear(at: date)
        if next != annualYear { annualYear = next }
        if view.page == .annual {
            if next == nil { navigate(.history) }
            else { refresh() }
        }
    }

    var page: Page { drillDown == nil ? view.page : .request }
    var back: Page? { drillDown == nil ? nil : view.page }
    var span: Point? { drillDown?.span }
    var chartRange: [Int]? { drillDown?.chartRange }
    var currentReport: Report? {
        guard let data, loadedRevision == revision || lastQuery == makeQuery(captured) else { return nil }
        return data
    }
    var requestReport: Report? { page == .request ? currentReport : nil }
    var query: Scope {
        var scope = drillDown?.scope ?? view.scope
        if drillDown == nil { scope.search = searches[page] ?? "" }
        scope.offset = offset
        return scope
    }
    @Published var evidenceFilter = EvidenceFilter.all
    @Published var settingsRoute: SettingsRoute?
    @Published private var offset = 0
    @Published private var searches = [Page: String]()
    @Published var gatewayFields = GatewayFields()
    @Published private var pendingSearch: String?
    var draftSearch: String {
        get { pendingSearch ?? query.search }
        set {
            if searchesLoadedRows {
                searches[page] = newValue
            } else if newValue.isEmpty {
                pendingSearch = nil
                if !query.search.isEmpty { edit { $0.search = "" } }
            } else {
                pendingSearch = newValue
            }
        }
    }
    func submitSearch() {
        guard let pendingSearch else { return }
        self.pendingSearch = nil
        let term = pendingSearch.trimmingCharacters(in: .whitespacesAndNewlines)
        if term != query.search { edit { $0.search = term } }
    }
    let defaults: UserDefaults?
    // Reading a price list waits for its provider.
    private let prices = Bridge()
    private var priceReads: Task<Void, Never>?
    @Published var view: ViewSelection {
        didSet {
            if view.page != oldValue.page {
                if oldValue.page == .resources { resources.leavePage() }
                if view.page == .resources { resources.beginVisit() }
            }
            if view.historySource != oldValue.historySource && isArchive { resetPage() }
            guard let defaults, view != oldValue else { return }
            defaults.set(try? JSONEncoder().encode(view), forKey: ViewSelection.key)
        }
    }
    @Published var data: Report?
    let resources = ResourceStore()
    let historyStore = HistoryStore()
    @Published private(set) var statusSources: [Source] = []
    var isGateway: Bool { isArchive && view.historySource == "Gateway" }
    var sources: [Source] { isGateway || isNetwork || readsOwnReport ? statusSources : data?.sources ?? [] }
    var unread: Bool {
        switch page {
        case .overview: overview.report == nil
        case .usage: limits.report == nil
        case .resources: resources.snapshot == nil
        case .annual, .network, .settings, .monitor: collector == nil
        default: data == nil
        }
    }
    @Published private(set) var breakdownScope = BreakdownScope.range
    @Published var options: [OptionRow] = []
    // From the last answer that named them, sorted by name. Empty while only this Mac is known.
    @Published var computers = [Computer]()
    @Published var sockets: [SocketRow] = []
    // Monitoring runs in another process, which is the only source of its state.
    let host: HostConnection
    private var links = Set<AnyCancellable>()
    var hub: HubState? { host.state?.gateway }
    var collection: HostState.Collection? { host.state?.collection }
    var active: Bool { collection?.active == true }
    // The last comparison with the totals of the clients found sessions that the index misses.
    var missesUsage: Bool { (host.state?.compared?.missing ?? 0) > 0 }
    @Published var panel = false
    @Published var hubPage = "Capture"
    @Published var captureError: String?
    @Published var networkError = false
    @Published var revision = 0
    private(set) var loadedRevision = 0
    // The revision for which Settings has asked for the list of computers.
    private var listedRevision: Int?
    @Published var windowVisible = true {
        didSet {
            live.visible = windowVisible
            reportWatched()
        }
    }
    var openSession: String? {
        didSet { reportWatched() }
    }
    private func reportWatched() {
        host.watched = Watched(page: windowVisible, session: windowVisible ? openSession : nil)
    }
    @Published var paused = false
    @Published var operation: CollectorCommand?
    private(set) var collector: CollectorStatus?
    // The running pass, or for a few seconds the one that just ended.
    @Published var calibration: Calibration?
    var calibrationResult: Task<Void, Never>?
    // Stays set from the first launch until the user asks for a calibration.
    @Published var calibrationDue: Bool {
        didSet { defaults?.set(!calibrationDue, forKey: Self.calibratedKey) }
    }
    static let calibratedKey = "historyCalibrated"
    // What stopped something the user asked for, or an own price file that cannot be read. A failed refresh
    // is a readIssue instead, since an alert would come back with every refresh.
    @Published var problem: String?
    @Published var detail: Trace?
    // Whole days.
    private struct Days: Equatable { var start, end: Date }
    @Published private var historyDays: Days
    @Published private var modelDays: Days
    private var showsModels: Bool { view.page == .model }
    var start: Date { showsModels ? modelDays.start : historyDays.start }
    var end: Date { showsModels ? modelDays.end : historyDays.end }
    @Published private(set) var chosen: Date
    // A chart or evidence link should never replace the user's saved page or viewing mode.
    private struct DrillDown {
        let span: Point?
        let chartRange: [Int]?
        var scope: Scope
        var minutes: Int
    }
    @Published private var drillDown: DrillDown?
    var minutes: Int {
        if let drillDown { return drillDown.minutes }
        if page == .usage { return view.usageMinutes }
        return page == .monitor ? view.live.minutes : view.range
    }
    var liveRanges: [(minutes: Int, label: String, title: String)] {
        if page == .monitor { return LiveSelection.windows }
        if page == .usage { return UsageTimeline.windows }
        return back == .monitor ? ViewSelection.rangesFromMonitor : ViewSelection.ranges
    }
    var liveRange: (minutes: Int, label: String, title: String)? {
        if page == .monitor { return LiveSelection.window(live.zoom.preview ?? minutes) }
        if page == .usage { return UsageTimeline.window(limits.zoom.preview ?? minutes) }
        if back == .monitor && LiveSelection.bounds.contains(minutes) { return LiveSelection.window(minutes) }
        return liveRanges.first { $0.minutes == minutes }
    }
    // Nil for dates that no preset names.
    var range: HistoryRange? { showsModels ? view.models.range : view.historyRange }
    var historyDates: String { historyDate(start) + " – " + historyDate(end) }
    var historyTitle: String { range?.title ?? historyDates }
    // Why the last read of the page failed, in the words of the source. The page keeps what it shows.
    @Published private(set) var readIssue: String?
    // The same for a reader, on History and Model. They keep the previous report while a new selection has no answer.
    @Published private(set) var historyIssue: String?
    let live = LiveStore()
    let overview = OverviewStore()
    let limits = LimitsStore()
    let limitsRefresh = LimitsRefresh()
    let mac = MacStore()
    let powerHelper = PowerHelper()
    let workHours = WorkHoursStore()
    private var loadID = 0
    private var loadingRevision: Int?
    var loading: Bool { loadingRevision == revision }
    // Publish the report once, after updating the query and timestamp it describes.
    var lastQuery: Scope?
    let refreshed = RefreshTime()
    var captured: Date { refreshed.date }
    // From the latest report, for what a page computes from all stored events.
    private(set) var stored = ""
    // The same for the gateway charts. Read with each refresh, so that a paused view stands still.
    private(set) var traffic: String?
    init(defaults: UserDefaults? = nil, now: Date = Date(), host: HostConnection = .shared) {
        self.defaults = defaults
        self.host = host
        calibrationDue = defaults?.bool(forKey: Self.calibratedKey) != true
        var saved = ViewSelection.restore(defaults)
        annualYear = Page.annualYear(at: now)
        if saved.page == .annual && Page.annualYear(at: now) == nil { saved.page = .history }
        view = saved
        let today = now.midnight
        let first = (saved.historyRange ?? .oneYear).start(through: today)
        historyDays = Days(start: first, end: today)
        modelDays = Days(start: (saved.models.range ?? .month).start(through: today), end: today)
        chosen = min(max(saved.selectedDay?.midnight ?? today, first), today)
        if saved.explored { breakdownScope = .day }
        host.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }.store(in: &links)
        host.$state.scan((HostState?.none, HostState?.none)) { ($0.1, $1) }
            .sink { [weak self] old, new in self?.follow(from: old, to: new) }.store(in: &links)
    }

    func resetView() {
        settingsRoute = nil
        evidenceFilter = .all
        view = ViewSelection()
        data = nil
        offset = 0
        searches.removeAll()
        gatewayFields = GatewayFields()
        pendingSearch = nil
        drillDown = nil
        let today = Date().midnight
        historyDays = Days(start: HistoryRange.oneYear.start(through: today), end: today)
        modelDays = Days(start: HistoryRange.month.start(through: today), end: today)
        chosen = today
        breakdownScope = .range
        for key in [
            ViewSelection.key, ViewSelection.detailTab, ViewSelection.fingerprintTab,
            ViewSelection.reportTab, ViewSelection.libraryDates,
        ] {
            defaults?.removeObject(forKey: key)
        }
        refresh()
    }
    var isArchive: Bool { page == .history }
    var isNetwork: Bool { page == .network }
    // History and Model read the same daily index.
    var usesHistoryRange: Bool { isArchive || page == .model }
    // These pages read their own reports, or none. Settings lists the sources.
    var readsOwnReport: Bool { page == .annual || page == .overview || page == .monitor || page == .usage || page == .resources || page == .settings }
    // These pages filter rows that are already loaded, so typing never reads the index.
    var searchesLoadedRows: Bool { isNetwork || page == .model || page == .monitor }

    // A whole History range of requests takes seconds to read, so refresh it far less often.
    func refreshInterval(_ seconds: Int) -> Int {
        if page == .usage || page == .resources { return max(seconds, 30) }
        return back == .model ? max(seconds, 60) : usesHistoryRange || page == .overview ? max(seconds, 5) : seconds
    }

    func refresh() {
        if historyIssue != nil { historyIssue = nil }
        if readIssue != nil { readIssue = nil }
        revision += 1
    }
    func refreshCurrentPage() {
        if page == .resources { resources.scan() } else { refresh() }
    }
    // Each answer with dollars names the price lists that are due, a list at most once an hour.
    func follow(_ pricing: Pricing?) {
        guard let pricing, !pricing.stale.isEmpty, !paused, priceReads == nil else { return }
        priceReads = Task {
            struct Answer: Decodable { let changed: Bool }
            defer { priceReads = nil }
            let answer = try? await prices.fetch(Answer.self, ["prices-refresh", jsonArg(pricing.stale)])
            if answer?.changed == true { refresh() }
        }
    }
    // Nil returns the model to its list price.
    func setPrice(_ rates: TokenRates?, for model: String) async {
        struct Change: Encodable { let model: String, rates: TokenRates? }
        do {
            _ = try await Bridge.shared.run(["set-price", jsonArg(Change(model: model, rates: rates))])
            refresh()
        } catch { problem = error.localizedDescription }
    }
    func sortSessions(by column: SessionOrder.Column) {
        view.sessionOrder = (view.sessionOrder ?? SessionOrder()).selecting(column)
        resetPage()
    }
    func resetPage() {
        offset = 0
        refresh()
    }
    func edit(_ update: (inout Scope) -> Void) {
        var updated = query
        update(&updated)
        if drillDown != nil {
            drillDown?.scope = updated
        } else {
            if updated.search != query.search { searches[page] = updated.search }
            view.scope = updated
        }
        resetPage()
    }
    func navigate(_ target: Page) {
        guard target != .annual || annualYear != nil else { return }
        if target != page || back != nil {
            offset = 0
            drillDown = nil
            pendingSearch = nil
            view.page = target
            data = nil
        }
        refresh()
    }
    // Show the same range on Model, with the details of one model or with the last selection.
    func openModels(_ name: String? = nil) {
        let computer = query.computer
        navigate(.model)
        view.scope.computer = computer
        if let name { view.models.picked = [name] }
        setRange(view.overview.range)
    }
    func showCapture(_ section: String = "Capture") {
        hubPage = section
        panel = true
    }
    // The search text and the session state have their own controls.
    func clearFilters() {
        if filtersGateway { gatewayFields = GatewayFields() }
        apply(Scope())
    }
    func selectFilter(_ key: WritableKeyPath<Scope, String>, _ value: String) {
        var filters = query
        guard filters[keyPath: key] != value else { return }
        filters[keyPath: key] = value
        if key == \.app { filters.project = "" }
        if key == \.app || key == \.project {
            filters.model = ""
            filters.window = ""
        }
        apply(filters)
    }
    func apply(_ filters: Scope) {
        edit { value in
            for k in filters.choices { value[keyPath: k] = filters[keyPath: k] }
            value.signal = ""
        }
    }
    func drill(_ p: Point? = nil, signal: String = "", model: String? = nil) {
        guard page != .request else { return }
        let edges = lastQuery?.edges ?? []
        var scope = query
        scope.signal = signal
        scope.state = ""
        if let model {
            scope.model = model
            scope.search = ""
        }
        pendingSearch = nil
        drillDown = DrillDown(
            span: p, chartRange: edges.count >= 2 ? [edges[0], edges[edges.count - 1]] : nil,
            scope: scope, minutes: view.range)
        resetPage()
    }
    func showSessions(for model: String) {
        guard page == .model, let edges = lastQuery?.edges, let first = edges.first, let last = edges.last,
            let stats = data?.total else { return }
        drill(Point(start: first, end: last, stats: stats, apps: [], models: [], shared: nil), model: model)
    }
    // Keep the range of the row on screen, even while another range loads.
    func openRequests(for lane: LiveReport.Lane) {
        pendingSearch = nil
        view.sessionID = lane.id
        drillDown = DrillDown(
            span: nil, chartRange: nil,
            scope: Scope(app: lane.app, project: lane.project, computer: lane.origin.map { $0.here ? Computer.this : $0.id } ?? ""),
            minutes: live.report?.minutes ?? view.live.minutes)
        resetPage()
    }
    func openHistory(on day: Date) {
        let computer = query.computer
        view.historySource = "Activity"
        updateHistoryRange(at: Date())
        if day < start || day > end { setRange(.oneYear) }
        navigate(.history)
        view.scope.computer = computer
        select(day, explore: true)
    }
    func openHistory(for model: String) {
        let scope = Scope(app: query.app, project: query.project, model: model)
        let (range, days, computer) = (view.models.range, modelDays, query.computer)
        navigate(.history)
        view.scope.computer = computer
        view.historySource = "Activity"
        if let range {
            // The calendar has no range below three months.
            setRange(HistoryRange.calendar.contains(range) ? range : .threeMonths)
        } else {
            setRange(days.start, days.end)
        }
        apply(scope)
    }
    // Show what Claude Code did not itemize, in a range that has all of it.
    func showUnitemized(since first: Int) {
        navigate(.model)
        draftSearch = ""
        apply(Scope())
        // Another computer sends nothing about them.
        view.scope.computer = ""
        let today = Date().midnight
        // The last 24 hours start in the middle of a day.
        setRange(HistoryRange.allCases.first { $0 != .day && $0.start(through: today).ms <= first } ?? .fiveYears)
        view.models.showsUnitemized = true
    }
    func returnFromRequest() {
        guard let target = back else { return }
        navigate(target)
    }
    func open(_ row: SessionRow) {
        let q = lastQuery
        detail = Trace(
            app: row.app, thread: row.thread, start: q?.edges.first ?? 0,
            end: isArchive || span != nil || back == .history ? (q?.edges.last ?? 0) : 0,
            computer: q?.computer ?? "")
    }
    func select(_ day: Date, explore: Bool, scope: BreakdownScope = .day) {
        chosen = min(max(day.midnight, start), end)
        if !isGateway { breakdownScope = scope }
        if history != nil { historyStore.rangeSelection = chosen }
        view.selectedDay = chosen == end && !explore ? nil : chosen
        let needsLoad = explore || view.explored
        view.explored = explore
        offset = 0
        if needsLoad { refresh() }
    }
    func showBreakdown(_ scope: BreakdownScope) {
        breakdownScope = scope
        // Its end has moved on since the last read.
        if scope.rolling != nil { refresh() }
    }
    func setRange(_ preset: HistoryRange, through today: Date = Date()) {
        setRange(preset.start(through: today), today, preset: preset)
    }
    func setRange(_ from: Date, _ to: Date, preset: HistoryRange? = nil) {
        let days = Days(start: from.midnight, end: to.midnight)
        if showsModels {
            view.models.range = preset
            modelDays = days
        } else {
            view.historyRange = preset
            historyDays = days
            view.explored = false
            view.selectedDay = nil
            chosen = days.end
            breakdownScope = .range
        }
        resetPage()
    }
    func updateHistoryRange(at now: Date) {
        let today = now.midnight
        guard let range, today != end else { return }
        let days = Days(start: range.start(through: today), end: today)
        if showsModels {
            modelDays = days
        } else {
            historyDays = days
            chosen = min(max(view.selectedDay?.midnight ?? today, start), end)
        }
    }
    func setMinutes(_ minutes: Int) {
        if page == .usage {
            limits.zoom.cancel()
            if UsageTimeline.bounds.contains(minutes), view.usageMinutes != minutes { view.usageMinutes = minutes }
            return
        }
        guard view.page.hasLiveFilters, span == nil else { return }
        if page == .monitor {
            live.zoom.cancel()
            if LiveSelection.bounds.contains(minutes), view.live.minutes != minutes { view.live.minutes = minutes }
            return
        }
        if drillDown != nil { drillDown?.minutes = minutes } else { view.range = minutes }
        resetPage()
    }
    func changePage(_ amount: Int) {
        offset = max(0, offset + amount)
        refresh()
    }
    func report(_ q: Scope) async throws -> Report {
        guard case .full(let report) = try await reply(q) else {
            throw Bridge.Failure(message: "Incomplete data. Refresh the local index.")
        }
        return report
    }
    // With the revision of a report of the same question, the helper answers that it still holds.
    func reply(_ q: Scope, after previous: Report? = nil) async throws -> ReportReply {
        var request = q
        request.revision = previous?.revision
        request.unpriced = previous?.pricing?.unpriced
        let reply = try await Bridge.shared.fetch(ReportReply.self, ["report", jsonArg(request)])
        guard reply.version == 2 else { throw Bridge.Failure(message: "Update the bundled collector.") }
        guard keep(reply.computers, asked: q.computer, scope: reply.scope) else { throw CancellationError() }
        return reply
    }
    func tone(_ name: String, byApp: Bool) -> SeriesTone { byApp ? .app(name) : .model(name) }

    // The page draws again only for news. The time of the read is published on its own.
    func publish(_ result: Report, query: Scope, at now: Date, key: Int, changed: Bool = false) {
        // Dates are written relative to today. The outer edges of a live range move with every read,
        // and no page that reads one draws its points.
        let news = changed || loadedRevision != key || now.midnight != captured.midnight
            || (isArchive && stored != result.stored)
            || (usesHistoryRange && lastQuery != query)
            || !result.draws(as: data, points: usesHistoryRange)
        loadedRevision = key
        lastQuery = query
        stored = result.stored
        collector = CollectorStatus(active: result.active)
        if news { data = result }
        refreshed.scope = result.scope
        refreshed.date = now
    }

    func loadStatus(at now: Date, key: Int) async {
        let status = try? await Bridge.status.fetch(
            CollectorStatus.self, ["collector-status", "--sources"] + (isGateway ? ["--traffic"] : []))
        guard !Task.isCancelled, key == revision else { return }
        let found = status?.sources ?? []
        let news = loadedRevision != key || now.midnight != captured.midnight || data != nil || statusSources != found
            || (isGateway && traffic != status?.traffic)
        collector = status
        traffic = status?.traffic
        loadedRevision = key
        lastQuery = nil
        if news {
            data = nil
            statusSources = found
        }
        refreshed.scope = nil
        refreshed.date = now
    }

    func publishSessions(_ rows: HistorySnapshot, key: Int) {
        let previous = historyStore.sessionSnapshot
        let news = loadedRevision != key || previous?.query != rows.query || !rows.report.draws(as: previous?.report)
        loadedRevision = key
        if news { objectWillChange.send() }
        historyStore.sessionSnapshot = rows
    }

    private func loadModels(at now: Date, key: Int) async throws {
        let q = makeQuery(now)
        // A refresh that the user asks for reads in full.
        let previous = lastQuery == q && loadedRevision == key ? data : nil
        let answer = try await reply(q, after: previous)
        guard !Task.isCancelled, key == revision else { return }
        let result: Report
        switch answer {
        case .unchanged(let fresh):
            guard let previous, previous.revision == fresh.revision else {
                throw Bridge.Failure(message: "Incomplete model data. Refresh the local index.")
            }
            result = previous.renewed(by: fresh)
        case .full(let report):
            guard report.modelUsage != nil else {
                throw Bridge.Failure(message: "Incomplete model data. Refresh the local index.")
            }
            result = report
        }
        publish(result, query: q, at: now, key: key)
        follow(result.pricing)
    }

    func load() async {
        guard !Task.isCancelled else { return }
        let now = Date()
        if readsOwnReport {
            let key = revision
            if page == .overview {
                let scope = OverviewScope(at: now, computer: query.computer)
                if await overview.load(scope, keep: { keep($0.computers, asked: $1, scope: $0.scope) }) { follow(overview.report?.pricing) }
            }
            if page == .usage, await limits.load() {
                _ = keep(limits.report?.computers, asked: "")
                follow(limits.report?.pricing)
            }
            if page == .resources {
                guard windowVisible else { return }
                // Collector state changes also advance revision. They do not invalidate the resource inventory.
                await resources.load(force: false)
                guard !Task.isCancelled, page == .resources, windowVisible else { return }
            }
            // Once per visit. A read that failed is tried again.
            if page == .settings, key == revision, listedRevision != key, await loadComputers() { listedRevision = key }
            // Once per visit is enough for the sources.
            if key == revision, loadedRevision != key || (statusSources.isEmpty && (page != .resources || collector == nil)) {
                await loadStatus(at: now, key: key)
            }
            return
        }
        if usesHistoryRange { updateHistoryRange(at: now) }
        let key = revision
        loadID += 1
        let id = loadID
        loadingRevision = key
        let activity = usesHistoryRange && !isGateway
        let models = page == .model
        var issue, reason: String?
        defer {
            if loadID == id {
                loadingRevision = nil
                if activity && Task.isCancelled { issue = (models ? "Model usage" : "History") + " read cancelled" }
                let next = key == revision ? issue : nil
                if historyIssue != next { historyIssue = next }
                // A cancelled read says nothing about the one before it.
                if !Task.isCancelled && readIssue != reason { readIssue = reason }
            }
        }
        do {
            if usesHistoryRange {
                if models {
                    try await loadModels(at: Date(), key: key)
                } else {
                    try await loadHistory(at: Date(), key: key)
                }
                return
            }
            if isNetwork {
                // The page reads its traffic itself and needs only the sources.
                await loadStatus(at: now, key: key)
                if view.networkTab == "Process sockets" { await loadSockets(for: key) }
                return
            }
            let q = makeQuery(now)
            let result = try await report(q)
            guard !Task.isCancelled, key == revision else { return }
            if result.threadCount <= q.offset && q.offset > 0 {
                resetPage()
                return
            }
            publish(result, query: q, at: now, key: key)
        } catch {
            guard !Task.isCancelled, key == revision else { return }
            if activity {
                issue = "Could not read \(models ? "model usage" : "history"). Try Refresh."
            }
            reason = error.localizedDescription
        }
    }
    func catalog() async {
        do {
            let rows = try await Bridge.shared.fetch([OptionRow].self, ["catalog"])
            if !Task.isCancelled { options = rows }
        } catch { if !Task.isCancelled { problem = error.localizedDescription } }
    }
}
