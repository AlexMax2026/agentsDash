import Foundation

extension Page {
    var hasLiveFilters: Bool {
        switch self {
        case .monitor, .request, .fingerprints: true
        case .overview, .model, .usage, .history, .annual, .network, .resources, .settings: false
        }
    }
}

private struct PageFilters: Codable, Equatable {
    var minutes = 60
    var app = "", project = "", model = "", window = "", content = "", direction = ""
    // Missing in the views of older versions.
    private var savedComputer: String?

    init() {}

    init(_ scope: Scope, page: Page, minutes: Int) {
        app = scope.app
        if page.showsBoth && !scope.computer.isEmpty { savedComputer = scope.computer }
        guard page != .network else { return }
        project = scope.project
        guard page != .model else { return }
        model = scope.model
        guard page.hasLiveFilters else { return }
        self.minutes = minutes
        window = scope.window
        content = scope.content
        direction = scope.direction
    }

    var scope: Scope {
        Scope(
            app: app, project: project, model: model, window: window, content: content, direction: direction,
            computer: savedComputer ?? "")
    }
}

struct SessionChart: Codable, Equatable {
    var logarithmic = false
}

// Only durable view choices belong here. Searches, drill-downs and request data stay in memory.
struct ViewSelection: Codable, Equatable {
    static let key = "dashboard.view"
    static let detailTab = "dashboard.detailTab"
    static let fingerprintTab = "dashboard.fingerprintTab"
    static let reportTab = "dashboard.reportTab"
    static let libraryDates = "dashboard.libraryDates"
    static let rangesFromMonitor = LiveSelection.windows + [
        (minutes: 4320, label: "3d", title: "Last 3 days"),
        (minutes: 0, label: "All", title: "All indexed"),
    ]
    static let ranges = rangesFromMonitor.filter { $0.minutes != 480 }
    var page = Page.overview
    private var pageFilters = [String: PageFilters]()
    private var currentFilters: PageFilters {
        get { pageFilters[page.rawValue] ?? PageFilters() }
        set { pageFilters[page.rawValue] = newValue == PageFilters() ? nil : newValue }
    }
    var range: Int {
        get { currentFilters.minutes }
        set { currentFilters.minutes = newValue }
    }
    var scope: Scope {
        get {
            var result = currentFilters.scope
            if page == .request { result.state = requestState ?? "" }
            return result
        }
        set {
            currentFilters = PageFilters(newValue, page: page, minutes: range)
            if page == .request { requestState = newValue.state.isEmpty ? nil : newValue.state }
        }
    }
    private var savedOverview: OverviewSelection?
    var overview: OverviewSelection {
        get { savedOverview ?? OverviewSelection() }
        set { savedOverview = newValue == OverviewSelection() ? nil : newValue }
    }
    private var savedUsageMinutes: Int?
    var usageMinutes: Int {
        get {
            guard let savedUsageMinutes, UsageTimeline.bounds.contains(savedUsageMinutes) else {
                return UsageTimeline.bounds.upperBound
            }
            return savedUsageMinutes
        }
        set { savedUsageMinutes = newValue == UsageTimeline.bounds.upperBound ? nil : newValue }
    }
    private var savedUnit: String?
    var usageUnit: UsageUnit {
        get { savedUnit.flatMap(UsageUnit.init) ?? .tokens }
        set { savedUnit = newValue == .tokens ? nil : newValue.rawValue }
    }
    private var requestState: String?
    var sessionOrder: SessionOrder?
    var sessionID: String?
    private var savedSessionChart: SessionChart?
    var sessionChart: SessionChart {
        get { savedSessionChart ?? SessionChart() }
        set { savedSessionChart = newValue == SessionChart() ? nil : newValue }
    }
    private var savedModelTable: ModelSelection?
    var models: ModelSelection {
        get { savedModelTable ?? ModelSelection() }
        set { savedModelTable = newValue == ModelSelection() ? nil : newValue }
    }
    private var savedLive: LiveSelection?
    var live: LiveSelection {
        get { savedLive ?? LiveSelection() }
        set { savedLive = newValue == LiveSelection() ? nil : newValue }
    }
    var networkTab = "Gateway traffic"
    var networkPeriod = "Today"
    var socketOrder = "Received"
    var historySource = "Activity"
    var historyMetric = "Bytes" {
        didSet { if oldValue != historyMetric { breakdownOrder = nil } }
    }
    // The hourly view has no distinct-model card. Preserve the calendar's selection on return.
    var dayMetric: String { historyMetric == "Models used" ? "Bytes" : historyMetric }
    var hourlyKey: String { dayMetric == "Bytes" && segment != "Total" ? segment : dayMetric }
    var historyGroup = "App"
    var breakdownOrder: BreakdownOrder?
    var period = "Daily"
    var segment = "Total"
    var explored = false
    var historyRange: HistoryRange? = .oneYear
    var selectedDay: Date?

    private static func decode(_ data: Data) -> Self? {
        let decoder = JSONDecoder()
        if let saved = try? decoder.decode(Self.self, from: data) { return saved }
        // The old global selection belongs only to the page the user left open.
        guard var values = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let page = values["page"] as? String
        else { return nil }
        if page == "Sessions" || page == "Request log" {
            values["page"] = Page.request.rawValue
        }
        let legacy = values["pageFilters"] == nil
        if legacy { values["pageFilters"] = [:] as [String: Any] }
        guard var saved = try? decoder.decode(Self.self, from: JSONSerialization.data(withJSONObject: values))
        else { return nil }
        if legacy {
            var scope = saved.scope
            for (key, value) in zip(scope.choices, values["filters"] as? [String] ?? []) {
                scope[keyPath: key] = value
            }
            if let minutes = values["range"] as? Int { saved.range = minutes }
            saved.scope = scope
        }
        return saved
    }

    static func restore(_ defaults: UserDefaults?) -> Self {
        guard let data = defaults?.data(forKey: key), var saved = decode(data) else { return Self() }
        if saved.historyRange == nil { saved.historyRange = .oneYear }
        if saved.models.range == nil { saved.models.range = ModelSelection().range }
        if !LiveSelection.bounds.contains(saved.live.minutes) {
            saved.live.minutes = LiveSelection().minutes
        }
        if let state = saved.requestState, !SessionStateFilter.values.contains(state) { saved.requestState = nil }
        for (page, filters) in saved.pageFilters {
            let minutes = filters.minutes
            if minutes == 5 || minutes == 15 {
                var updated = filters
                updated.minutes = PageFilters().minutes
                saved.pageFilters[page] = updated == PageFilters() ? nil : updated
            } else if !ranges.contains(where: { $0.minutes == minutes }) {
                return Self()
            }
        }
        return saved
    }
}
