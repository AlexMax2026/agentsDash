import AppKit
import SwiftUI

extension EnvironmentValues {
    @Entry var dashboardActive = true
}

struct StarInvitation {
    let defaults: UserDefaults
    private static let firstUse = "starInvitation.firstUse"
    private static let answeredKey = "starInvitation.answered"

    var answered: Bool { defaults.bool(forKey: Self.answeredKey) }

    func deadline(at now: Date = Date()) -> Date? {
        guard !answered else { return nil }
        let start = defaults.object(forKey: Self.firstUse) as? Date
        if start == nil { defaults.set(now, forKey: Self.firstUse) }
        return (start ?? now).addingTimeInterval(24 * 60 * 60)
    }

    func markAnswered() { defaults.set(true, forKey: Self.answeredKey) }
}

struct Dashboard: View {
    @ObservedObject var m: AppState
    let evaluations: EvalStore
    @State private var appActive = NSApp.isActive
    @State private var activation = 0
    @AppStorage("sidebarCollapsed") private var collapsed: Bool?
    @State private var peek = SidebarPeek.closed
    @FocusState private var navigationFocus: Sidebar.Focus?
    @AppStorage("theme") var theme = "Dark"
    @AppStorage("interval") var interval = 3
    @Environment(\.accessibilityReduceTransparency) var solid
    var body: some View {
        live
    }
    private var layout: some View {
        GeometryReader { geo in
            let frame = DashboardLayout(size: geo.size, collapsed: collapsed)
            ZStack(alignment: .topLeading) {
                report(frame)
                    .sheet(isPresented: $m.panel) { CapturePanel(m: m) }
                    .frame(width: frame.bodyWidth)
                    .environment(\.dashboardWidth, frame.bodyWidth)
                    .environment(\.dashboardHeight, geo.size.height)
                    .environment(\.dashboardRail, frame.rail)
                    .padding(.leading, frame.sidebar)
                Sidebar(m: m, layout: frame, collapsed: $collapsed, peek: $peek, focus: $navigationFocus)
            }
            .background {
                if peek != .closed {
                    Button("Close sidebar") {
                        peek = .closed
                    }.keyboardShortcut(.cancelAction).opacity(0).accessibilityHidden(true)
                }
            }
            .onChange(of: frame.rail) { peek = .closed }
        }.foregroundStyle(primaryInk).font(.system(size: 13))
            .background { backdrop }
            .modifier(IslandStart(m: m))
            .preferredColorScheme(theme == "Dark" ? .dark : .light)
    }
    private func report(_ frame: DashboardLayout) -> some View {
        VStack(spacing: 0) {
            Toolbar(m: m, evaluations: evaluations).zIndex(2)
            Hairline()
            if m.host.lost {
                HStack {
                    Label("Monitoring stopped", systemImage: "exclamationmark.triangle.fill").foregroundStyle(gold)
                    Text("The menu bar app is not running, so new activity is not recorded.").lineLimit(1)
                    Spacer()
                }.bar(34)
                Hairline()
            }
            ForEach(m.host.state?.pendingQuestions ?? []) { question in
                LinkQuestionBanner(question: question) { command, answer in
                    do { try await m.host.send(command, answer) }
                    catch { m.problem = error.localizedDescription }
                }
            }
            ScopeBanner(m: m)
            PageLosses(m: m, live: m.live, overview: m.overview)
            // Keep wide charts reachable when the user pins labels in a narrow window.
            GeometryReader { area in
                ScrollView(frame.reportWidth > frame.bodyWidth ? .horizontal : []) {
                    content
                        .environment(\.dashboardWidth, frame.reportWidth)
                        .frame(width: frame.reportWidth, height: area.size.height)
                }
            }
            Hairline()
            if m.collection?.state == .paused, !m.sources.isEmpty, m.sources.allSatisfy({ $0.files == 0 }), !m.isNetwork {
                Label(
                    "Start the collector to index Codex, Claude Code and Antigravity logs locally. Collection continues in the menu bar when you close the window.",
                    systemImage: "info.circle"
                ).hintLabel().frame(maxWidth: .infinity, alignment: .leading).bar(34)
                Hairline()
            }
            footer
        }
    }
    private var live: some View {
        layout
            .onChange(of: theme, initial: true) { _, mode in
                NSApp.appearance = NSAppearance(named: mode == "Dark" ? .darkAqua : .aqua)
            }
            .onAppear { if NSApp.isActive { activate() } }
            .onReceive(NotificationCenter.default.publisher(for: .NSCalendarDayChanged)) { _ in m.checkAnnualWindow() }
            .onReceive(NotificationCenter.default.publisher(for: .NSSystemTimeZoneDidChange)) { _ in m.checkAnnualWindow() }
            .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didWakeNotification)) { _ in m.checkAnnualWindow() }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
                if m.annualYear != Page.annualYear(at: Date()) { m.checkAnnualWindow() }
                activate()
            }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in
                appActive = false
                if peek == .hover { peek = .closed }
            }
            .task(id: [m.revision, activation, m.windowVisible ? 1 : 0, m.paused ? 1 : 0, m.page == .resources && !appActive ? 1 : 0]) {
                guard pageActive || (m.windowVisible && m.unread && m.page != .resources) else { return }
                let forced = m.unread || m.loadedRevision != m.revision
                if forced || canRefresh { await m.load() }
                while pageActive && !m.paused && !Task.isCancelled {
                    do { try await Task.sleep(for: .seconds(m.refreshInterval(interval))) } catch {
                        return
                    }
                    if canRefresh { await m.load() }
                }
            }
            .sheet(item: $m.detail) { trace in
                Detail(
                    origin: trace, live: m.active && !m.paused && !m.isArchive && m.span == nil && m.back != .history)
                    .environment(\.dashboardActive, appActive && m.windowVisible)
            }
            .environment(\.dashboardActive, pageActive)
            .alert(
                "Local monitor", isPresented: Binding(get: { m.problem != nil }, set: { if !$0 { m.problem = nil } })
            ) {
                Button("Close", role: .cancel) {}
            } message: {
                Text(m.problem ?? "")
            }
    }
    private func activate() {
        guard !appActive else { return }
        // Wake only a sleeping page. Keep the current timer or in-flight calendar across focus changes.
        if !pageActive && !m.loading { activation += 1 }
        appActive = true
    }
    private var pageActive: Bool {
        // Overview can stay visible on another display. Monitor manages its own visible-window timer.
        m.windowVisible && (appActive || m.page == .overview)
    }
    private var canRefresh: Bool {
        pageActive && !m.paused && !m.busy && m.detail == nil
    }
    @ViewBuilder var backdrop: some View {
        let dark = theme == "Dark"
        ZStack {
            if !solid { WindowGlassBackdrop() }
            LinearGradient(
                colors: dark
                    ? [
                        Color(red: 0.105, green: 0.106, blue: 0.138), Color(red: 0.055, green: 0.053, blue: 0.074),
                        Color(red: 0.032, green: 0.038, blue: 0.055),
                    ] : [Color(white: 0.964), Color(white: 0.997)], startPoint: .top, endPoint: .bottom
            ).opacity(solid ? 1 : 0.89)
            if !solid {
                RadialGradient(
                    colors: [peach.opacity(dark ? 0.074 : 0.04), .clear], center: .init(x: 0.23, y: 0.28),
                    startRadius: 0, endRadius: 450)
                RadialGradient(
                    colors: [mauve.opacity(dark ? 0.046 : 0.025), .clear], center: .topTrailing, startRadius: 0,
                    endRadius: 490)
            }
        }
    }
    @ViewBuilder var content: some View {
        switch m.page {
        case .overview: Overview(m: m)
        case .monitor: MonitorPage(m: m)
        case .model: ModelPage(m: m, evaluations: evaluations)
        case .usage: UsagePage(m: m)
        case .history: History(m: m)
        case .annual: AnnualPage(m: m)
        case .request: SessionExplorer(m: m)
        case .network: ScrollView { NetworkPage(m: m) }
        case .fingerprints:
            GeometryReader { area in
                Fingerprints(m: m, store: evaluations).environment(\.dashboardHeight, area.size.height)
            }
        case .resources: ResourcePage(store: m.resources)
        case .settings: SettingsPage(m: m)
        }
    }
    var footer: some View {
        HStack(spacing: 12) {
            CollectorBadge(m: m)
            if m.paused {
                Label("View paused", systemImage: "pause.circle.fill").foregroundStyle(gold).fixedSize()
                    .help("Automatic refresh is paused. Collector controls remain available.")
            }
            if let status = m.calibration, !m.busy, m.page != .settings, !m.isArchive || m.view.explored {
                CalibrationProgress(status: status, compact: true)
            } else if m.page == .monitor {
                LiveFooter(live: m.live) { m.refresh() }
            } else if m.page == .overview {
                OverviewFooter(store: m.overview) { m.refresh() }
            } else if m.page == .usage {
                UsageFooter(store: m.limits) { m.refresh() }
            } else if m.page == .resources {
                ResourceFooter(store: m.resources)
            } else if m.isGateway {
                Text("Recorded gateway traffic").hintLabel()
            } else if m.isNetwork {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 12) {
                        updated
                        Hairline(vertical: true).frame(height: 14)
                        Text(m.view.networkTab == "Gateway traffic"
                            ? "Provider connection bytes" : "Process counters · TCP / UDP").hintLabel()
                    }.fixedSize()
                    updated.fixedSize()
                    Color.clear.frame(width: 0, height: 0)
                }.layoutPriority(-1)
            } else if let r = m.isArchive ? (m.view.explored ? m.hours : m.history) : m.currentReport {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 12) {
                        updated
                        Hairline(vertical: true).frame(height: 14)
                        if m.page == .fingerprints && evaluations.tab == "Observed" && m.evidenceFilter != .all {
                            let matches = r.evidence.filter(m.evidenceFilter.includes)
                            let responses = matches.reduce(0) { $0 + $1.stats.responses }
                            Text("\(countLabel(matches.count, "model"))  ·  \(countLabel(responses, "response"))").hintLabel()
                        } else {
                            let calls = countLabel(r.total.responses, m.page == .request ? "model call" : "response")
                            Text("\(countLabel(r.total.threads, "session"))  ·  \(calls)").hintLabel()
                        }
                    }.fixedSize()
                    updated.fixedSize()
                    Color.clear.frame(width: 0, height: 0)
                }.layoutPriority(-1)
            }
            if m.showsReport { RefreshIssue(reason: m.readIssue) }
            Spacer(minLength: 0)
            ExportProgress()
            if !m.host.lost && !m.paused {
                ComputerLabel(m: m, overview: m.overview, limits: m.limits)
            }
            Button(m.hub?.config.dev == true ? "Dev" : "Standard") { m.showCapture() }
                .buttonStyle(GlassCommand()).fixedSize()
            Button(m.paused ? "Resume view" : "Pause view") {
                m.paused.toggle()
                if !m.paused { m.refresh() }
            }.buttonStyle(GlassCommand()).fixedSize()
                .help("Pause or resume automatic refresh. Collection and approval deadlines continue.")
            Hairline(vertical: true).frame(height: 16)
            CollectorControls(m: m)
        }.font(.system(size: 12)).lineLimit(1).padding(.horizontal, 19).frame(height: 46)
            .background(secondaryInk.opacity(0.065))
    }
    private var updated: some View { LastRead(time: m.refreshed) { m.refresh() } }

}

private struct LastRead: View {
    @ObservedObject var time: RefreshTime
    let refresh: () -> Void

    var body: some View { UpdatedButton(time: time.date.ms, refresh: refresh) }
}


private struct PageLosses: View {
    @ObservedObject var m: AppState
    @ObservedObject var live: LiveStore
    @ObservedObject var overview: OverviewStore

    private var lost: Int? {
        // The notes of the scope tell it by computer.
        guard m.scope == nil else { return nil }
        return switch m.page {
        case .overview: overview.report?.lost
        case .monitor: live.report?.lost
        case .history: (m.view.explored ? m.displayedHours : m.displayedRange)?.lost
        case .model, .request: m.data?.lost
        case .annual, .usage, .network, .fingerprints, .resources, .settings: nil
        }
    }
    var body: some View { LostEvents(count: lost) }
}
