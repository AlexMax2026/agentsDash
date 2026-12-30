import SwiftUI

// What runs now and what this Mac does for it at the top, then models and what is left, bars for the past week and day, and every
// session of the week on the right.
struct Overview: View {
    @ObservedObject var m: AppState
    @ObservedObject private var store: OverviewStore
    @StateObject private var tip = HoverTip()
    @StateObject private var cursor = HourCursor()
    @State private var limitsActivation = 0
    @Environment(\.dashboardActive) private var active

    init(m: AppState) {
        self.m = m
        store = m.overview
    }

    var body: some View {
        GeometryReader { geo in
            if let report = store.report, let scope = store.scope {
                Group {
                    if report.awaitingFirstSession {
                        firstSession(report, geo.size)
                    } else {
                        page(report, scope, geo.size)
                    }
                }.coordinateSpace(.named(HoverTip.space)).overlay { HoverTipLayer(tip: tip) }
            } else {
                VStack {
                    if m.choosesComputer { ComputerPicker(m: m).padding(.top, 12) }
                    if let issue = store.issue {
                        UnreadIndex(reason: issue)
                    } else {
                        ProgressView("Reading the local index…").frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
        }
        // Overview can remain live on a second display. Returning only needs to recheck clients.
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if active && !m.paused { limitsActivation += 1 }
        }
        .task(id: active && !m.paused ? limitsActivation : nil) {
            if active && !m.paused { await m.limitsRefresh.keepCurrent(m.host, m.refresh) }
        }
        .task(id: active && !m.paused) {
            if active && !m.paused { await m.mac.follow(m.host) }
        }
    }

    struct Rows {
        let height, middleHeight, middleInset, chartHeight: CGFloat
        let stacked: Bool
        let compact: Bool

        init(pageHeight: CGFloat, pageWidth: CGFloat) {
            let available = max(0, pageHeight - 2 * 0.7)
            middleHeight = min(302, available / 3)
            stacked = pageWidth < 1150 && pageHeight >= 1000
            height = stacked ? 320 : (available - middleHeight) / 2
            chartHeight = available - middleHeight - height
            compact = pageHeight < 510
            middleInset = min(14, max(3, pageHeight * 0.05 - 19))
        }
    }

    private func machine(_ report: OverviewReport, column: CGFloat, margin: CGFloat, header: HourHeader) -> some View {
        HStack(spacing: 0) {
            OverviewLive(report: report, tip: tip, cursor: cursor, margin: margin, header: header) { m.navigate(.monitor) }
            Hairline(vertical: true)
            OverviewMac(
                store: m.mac, helper: m.powerHelper, end: report.pace.time(OverviewPace.points - 1),
                tip: tip, cursor: cursor, column: column, margin: margin, header: header
            ) {
                m.settingsRoute = SettingsRoute(.general, "Power per agent")
                m.navigate(.settings)
            }
        }
    }

    private func firstSession(_ report: OverviewReport, _ size: CGSize) -> some View {
        VStack(spacing: 0) {
            machine(report, column: max(0, (size.width / 2 - 1.4) / 2), margin: 19, header: HourHeader(pageHeight: size.height))
                .frame(height: size.height / 2)
            Hairline()
            VStack(spacing: 15) {
                Image(systemName: "chart.xyaxis.line").font(.system(size: 24)).foregroundStyle(secondaryInk)
                Text("No activity recorded yet").font(.headline)
                Note(text: "Sessions, model usage and trends appear after the collector indexes your first session.")
                if m.choosesComputer { ComputerPicker(m: m) }
                Button {
                    m.settingsRoute = SettingsRoute(.sources)
                    m.navigate(.settings)
                } label: {
                    HStack(spacing: 5) {
                        Text("Review log sources")
                        Image(systemName: "arrow.up.right").font(.system(size: 11))
                    }
                }.buttonStyle(GlassCommand())
            }.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func page(_ report: OverviewReport, _ scope: OverviewScope, _ size: CGSize) -> some View {
        let narrow = size.width < 1150
        let side = min(408, max(274, size.width * 0.22 + 67))
        let margin = min(19, max(13, size.width * 0.025 - 10.5))
        let left = max(0, size.width - side - 0.7)
        let column = max(0, (left - 1.4) / 3)
        let rows = Rows(pageHeight: size.height, pageWidth: size.width)
        let header = HourHeader(pageHeight: size.height)
        return HStack(spacing: 0) {
            VStack(spacing: 0) {
                machine(report, column: column, margin: margin, header: header).frame(height: rows.height)
                Hairline()
                HStack(alignment: .top, spacing: 0) {
                    OverviewModels(
                        m: m, usage: report.usage, tip: tip, width: column * 2 + 0.7, margin: margin)
                        .padding(.vertical, rows.middleInset)
                    Hairline(vertical: true)
                    OverviewLimits(
                        limits: report.limits, computers: report.computers ?? [], now: report.now, tip: tip,
                        margin: margin, narrow: narrow, otherAccounts: report.otherAccounts ?? [],
                        showAccount: { id in
                            m.limits.focusAccount = id
                            m.navigate(.usage)
                        }
                    ).frame(width: column).padding(.vertical, rows.middleInset)
                }.frame(height: rows.middleHeight)
                Hairline()
                OverviewCharts(m: m, usage: report.usage, scope: scope, tip: tip, margin: margin,
                               compact: rows.compact, stacked: rows.stacked, tight: size.width < 1050)
                    .frame(height: rows.chartHeight)
            }.frame(width: left)
            Hairline(vertical: true)
            OverviewSessions(
                m: m, store: store, report: report, tip: tip, narrow: narrow,
                rowHeight: min(54, max(44, 0.016 * size.height + 34))
            ).frame(width: side)
        }
    }
}

struct OverviewFooter: View {
    @ObservedObject var store: OverviewStore
    let refresh: () -> Void

    var body: some View {
        if let report = store.report {
            UpdatedButton(time: report.now, refresh: refresh).fixedSize()
            RefreshIssue(reason: store.issue)
        }
    }
}
