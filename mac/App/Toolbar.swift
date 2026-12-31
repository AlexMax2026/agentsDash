import SwiftUI

struct Toolbar: View {
    @ObservedObject var m: AppState
    @ObservedObject var evaluations: EvalStore

    @ObservedObject private var export = RequestExport.shared
    @AppStorage("theme") private var theme = "Dark"
    @Environment(\.dashboardWidth) private var width
    @Environment(\.dashboardRail) private var rail
    @State private var searching = false
    @State private var filtering = false

    private var filterable: Bool {
        !m.readsOwnReport && (m.page != .fingerprints || evaluations.tab == "Observed")
    }
    private var showsRange: Bool { filterable && m.view.page.hasLiveFilters && m.span == nil }
    private var showsSearch: Bool { searching || !m.draftSearch.isEmpty || !m.query.search.isEmpty }
    private var approvals: [Review] { m.hub?.pending ?? [] }

    var body: some View {
        HStack(spacing: 4) {
            HStack(spacing: width < 1050 ? 8 : width < 1110 ? 10 : 14) {
                Text(m.page.title).font(.system(size: 15, weight: .semibold)).fixedSize()
                if ![.overview, .request, .model].contains(m.page) {
                    Hairline(vertical: true).frame(height: 17)
                    pageActions
                }
            }.layoutPriority(6)
            Spacer(minLength: 6)
            if !approvals.isEmpty { approval.layoutPriority(2) }
            if filterable {
                if m.page != .model { search.layoutPriority(3) }
                filter.layoutPriority(4)
            }
            if let back = m.back { origin(back).layoutPriority(5) }
            if m.choosesComputer { ComputerPicker(m: m).layoutPriority(1.5) }
            if m.page == .overview { OverviewControls(m: m) }
            range.layoutPriority(1)
            more
        }.font(.system(size: 12.5, weight: .medium)).lineLimit(1)
            // Leave room for the window controls.
            .environment(\.dashboardToolbar, true)
            .padding(.leading, rail ? DashboardLayout.railToolbarInset : 19).padding(.trailing, 14).frame(height: 48)
            .background(secondaryInk.opacity(0.045))
            .background { shortcuts }
            .onChange(of: m.page) { _, _ in searching = false; filtering = false }
    }

    @ViewBuilder private var pageActions: some View {
        switch m.page {
        case .overview, .request, .model: EmptyView()
        case .monitor: MonitorActions(m: m)
        case .usage: UsageActions(m: m)
        case .history: HistoryActions(m: m)
        case .annual:
            Link("github.com/AlexMax2026/agentsDash ↗", destination: AnnualPage.repository)
                .foregroundStyle(aqua)
        case .network:
            traffic("Gateway", "Sockets")
        case .fingerprints: FingerprintActions(store: evaluations)
        case .resources: ResourceToolbar(store: m.resources)
        case .settings: SettingsActions(m: m)
        }
    }

    private var approval: some View {
        Button { m.showCapture("Approvals") } label: {
            HStack(spacing: 6) {
                Image(systemName: "hand.raised.fill")
                ViewThatFits(in: .horizontal) {
                    Text(countLabel(approvals.count, "approval")).fixedSize()
                    Text(number(approvals.count)).fixedSize()
                }.monospacedDigit()
            }.toolLabel(gold)
        }.buttonStyle(.plain).accessibilityLabel("Review " + countLabel(approvals.count, "approval"))
            .help(approvals.first.map { "Review  ·  \(agentName($0.app))  ·  \($0.side)  ·  \($0.host)" } ?? "")
    }

    @ViewBuilder private var search: some View {
        if showsSearch {
            PageSearch(m: m, prompt: prompt, open: $searching)
                .frame(minWidth: 114, maxWidth: m.choosesComputer ? 168 : width < 1110 ? 158 : 212)
        } else {
            Button { searching = true } label: {
                Image(systemName: "magnifyingglass").font(.system(size: 14, weight: .medium)).toolLabel()
            }.buttonStyle(.plain).keyboardShortcut("k").help("Search this page  ⌘K")
                .accessibilityLabel("Search this page")
        }
    }

    private var prompt: String {
        switch m.page {
        case .network:
            m.filtersGateway ? "Host, IP, model or session" : "Process, IP or port"
        default: m.isGateway ? "Search gateway traffic" : "Project, model, session or call"
        }
    }

    private var filter: some View {
        let values = m.filterValues
        let active = !values.isEmpty
        return HStack(spacing: 0) {
            Button { filtering.toggle() } label: {
                let icon = Image(systemName: "line.3.horizontal.decrease")
                ViewThatFits(in: .horizontal) {
                    if active {
                        if width >= 1110 && !showsSearch && !m.choosesComputer {
                            HStack(spacing: 6) { icon; names(values, showing: 2) }
                            HStack(spacing: 6) { icon; names(values, showing: 1) }
                        }
                        HStack(spacing: 6) { icon; Text(number(values.count)).fixedSize() }
                    } else {
                        if width >= 1110 { HStack(spacing: 6) { icon; Text("Filter").fixedSize() } }
                        icon
                    }
                }.monospacedDigit().padding(.leading, 8).padding(.trailing, active ? 4 : 8).frame(height: 28).contentShape(Rectangle())
            }.keyboardShortcut("f", modifiers: [.command, .shift])
                .help(active ? values.joined(separator: " · ") : "Filter this page  ⇧⌘F")
                .accessibilityLabel("Filter").accessibilityValue(active ? values.joined(separator: ", ") : "None")
                .popover(isPresented: $filtering, arrowEdge: .bottom) { FilterPanel(m: m) }
            if active {
                Button { m.clearFilters() } label: {
                    Image(systemName: "xmark").font(.system(size: 11, weight: .semibold))
                        .padding(.leading, 4).padding(.trailing, 8).frame(height: 28).contentShape(Rectangle())
                }.help("Clear filters").accessibilityLabel("Clear filters")
            }
        }.buttonStyle(.plain).foregroundStyle(active ? aqua : primaryInk)
            .modifier(ToolFill(tint: active ? aqua : secondaryInk, rest: active ? 0.11 : 0))
    }

    private func names(_ values: [String], showing count: Int) -> some View {
        HStack(spacing: 4) {
            Hug(limit: width < 1110 ? 92 : 140) { Text(values.prefix(count).joined(separator: " · ")) }
            if values.count > count { Text("+\(values.count - count)").fixedSize() }
        }
    }

    private func origin(_ back: Page) -> some View {
        let limit = limit
        return Button { m.returnFromRequest() } label: {
            HStack(spacing: 6) {
                Image(systemName: "chevron.left").font(.system(size: 11, weight: .semibold))
                ViewThatFits(in: .horizontal) {
                    if let limit {
                        Text(back.title + " · " + limit).fixedSize()
                        Text(limit).fixedSize()
                    }
                    Text(back.title).fixedSize()
                    Color.clear.frame(width: 0, height: 0)
                }.monospacedDigit()
                Image(systemName: "xmark").font(.system(size: 11, weight: .semibold))
            }.toolLabel(aqua)
        }.buttonStyle(.plain).help("Back to " + back.title)
            .accessibilityLabel("Back to " + back.title).accessibilityValue(limit ?? "")
    }

    private var limit: String? {
        if m.back == .model { return m.historyTitle }
        if let span = m.span {
            let first = Date(ms: span.start)
            let seconds = span.start % 60_000 != 0 || span.end % 60_000 != 0
            let day = Calendar.current.isDateInToday(first) ? "" : shortDay(first) + ", "
            return day + clockTime(span.start, seconds: seconds) + " – " + clockTime(span.end, seconds: seconds)
        }
        if m.back == .history { return shortDay(m.chosen) }
        return m.query.signal.isEmpty ? nil : "Model evidence"
    }

    @ViewBuilder private var range: some View {
        if m.page == .model || m.isGateway {
            CalendarRangePicker(m: m)
        } else if m.isNetwork {
            if m.filtersGateway {
                Segments(items: ["Today", "7 days", "Retained"], value: $m.view.networkPeriod)
            }
        } else if m.page == .monitor || showsRange {
            LiveRangePicker(m: m)
        }
    }

    private func traffic(_ gateway: String, _ sockets: String) -> some View {
        Segments(
            items: [gateway, sockets],
            value: Binding(
                get: { m.view.networkTab == "Gateway traffic" ? gateway : sockets },
                set: { show($0 == gateway ? "Gateway traffic" : "Process sockets") }))
    }

    private func show(_ tab: String) {
        m.view.networkTab = tab
        m.refresh()
    }

    // A closed menu does not answer its shortcuts.
    private var shortcuts: some View {
        Group {
            Button("Refresh now") { m.refreshCurrentPage() }.keyboardShortcut("r")
            Button("Settings") {
                if m.updates.status?.pending != nil { m.openUpdateSettings() }
                else { m.navigate(.settings) }
            }.keyboardShortcut(",")
        }.opacity(0).accessibilityHidden(true)
    }

    private var more: some View {
        Menu {
            Button("Refresh now") { m.refreshCurrentPage() }.keyboardShortcut("r")
            if m.page == .request {
                Button("Export requests as JSON…") { export.start(m) }
                    .disabled(m.requestExportScope == nil || export.task != nil)
                    .help(m.computers.count > 1
                          ? "Export requests from the selected computers, including all statuses."
                          : "Export local requests, including all statuses.")
            }
            Divider()
            Button("Capture and approvals") { m.showCapture() }
            Button(theme == "Dark" ? "Light appearance" : "Dark appearance") {
                theme = theme == "Dark" ? "Light" : "Dark"
            }
        } label: {
            Image(systemName: "ellipsis").font(.system(size: 14, weight: .semibold)).toolLabel()
        }.toolMenu().help("More").accessibilityLabel("More")
    }
}

struct CalendarRangePicker: View {
    @ObservedObject var m: AppState

    var body: some View {
        ViewThatFits(in: .horizontal) {
            historyRange(m.historyTitle)
            if let preset = m.range { historyRange(preset.rawValue) }
        }.font(.system(size: 12.5, weight: .medium))
    }

    private func historyRange(_ title: String) -> some View {
        let ranges = m.isArchive ? HistoryRange.calendar : HistoryRange.allCases
        return ToolPicker(
            name: "Time range", title: title, help: m.historyDates, items: ranges.map { ($0, $0.title) },
            value: Binding(get: { m.range }, set: { if let range = $0 { m.setRange(range) } }))
    }
}

struct LiveRangePicker: View {
    @ObservedObject var m: AppState

    var body: some View {
        ViewThatFits(in: .horizontal) {
            liveRange(m.liveRange?.title)
            liveRange(m.liveRange?.label)
        }.font(.system(size: 12.5, weight: .medium))
    }

    private func liveRange(_ title: String?) -> some View {
        ToolPicker(
            name: "Time range", title: title ?? "Time range", help: "Time range",
            items: m.liveRanges.map { ($0.minutes, $0.title) },
            value: Binding(
                get: { m.liveRanges.first { $0.minutes == m.minutes }?.minutes },
                set: { if let minutes = $0 { m.setMinutes(minutes) } }))
    }
}

struct ComputerPicker: View {
    @ObservedObject var m: AppState

    var body: some View {
        ViewThatFits(in: .horizontal) {
            computer(titled: true)
            if m.page == .overview {
                computer(titled: true, compact: true)
            } else {
                computer(titled: false)
            }
        }.font(.system(size: 12.5, weight: .medium))
    }

    static func compactName(_ chosen: Computer?, among computers: [Computer]) -> String {
        guard let chosen else { return "All" }
        let suffix = chosen.name.suffix(7)
        if computers.contains(where: { $0.id != chosen.id && $0.name.suffix(7) == suffix }),
           let index = computers.firstIndex(where: { $0.id == chosen.id }) {
            return "PC \(index + 1)"
        }
        return chosen.name.count > 8 ? "…" + String(suffix) : chosen.name
    }

    private func computer(titled: Bool, compact: Bool = false) -> some View {
        let chosen = m.chosenComputer
        let title = chosen?.name ?? "All computers"
        let help = m.page == .overview ? "Computer for Live, breakdown, trends and sessions · " + title
            : titled ? "Computer" : chosen?.name ?? "Computer"
        return ToolPicker(
            name: "Computer", title: title, help: help, items: m.computerChoices,
            value: Binding(get: { m.query.computer }, set: { if let id = $0 { m.chooseComputer(id) } }),
            icon: "desktopcomputer", tint: chosen == nil ? nil : aqua, titled: titled,
            compactTitle: compact ? Self.compactName(chosen, among: m.computers) : nil)
    }
}

private struct ToolPicker<Value: Hashable>: View {
    let name, title, help: String
    let items: [(value: Value, title: String)]
    @Binding var value: Value?
    var icon: String?
    var tint: Color?
    var titled = true
    var compactTitle: String?

    var body: some View {
        Menu {
            Picker(name, selection: $value) {
                ForEach(items, id: \.value) { Text($0.title).tag(Optional($0.value)) }
            }.pickerStyle(.inline).labelsHidden()
        } label: {
            HStack(spacing: 6) {
                if let icon { Image(systemName: icon) }
                if titled { Hug(limit: icon == nil ? .infinity : 120) { Text(compactTitle ?? title).truncationMode(.middle) } }
                Image(systemName: "chevron.down").font(.system(size: 11)).foregroundStyle(tint ?? secondaryInk)
            }.toolLabel(tint)
                .background(secondaryInk.opacity(0.075), in: RoundedRectangle(cornerRadius: 8))
        }.toolMenu().help(help).accessibilityLabel(name).accessibilityValue(title)
    }
}

private struct Hug: Layout {
    let limit: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let size = subviews[0].sizeThatFits(.unspecified)
        return CGSize(width: min(size.width, limit), height: size.height)
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews[0].place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}
