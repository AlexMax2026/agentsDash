import SwiftUI

struct HistoryActions: View {
    @ObservedObject var m: AppState

    var body: some View {
        if !m.isGateway && m.view.explored {
            HStack(spacing: 9) {
                Button {
                    m.view.explored = false
                    m.resetPage()
                } label: {
                    Label("Activity", systemImage: "chevron.left").toolLabel()
                }.buttonStyle(.plain).foregroundStyle(aqua).accessibilityLabel("Back to History")
                Text(historyDate(m.chosen)).fontWeight(.semibold).help(fullDay(m.chosen))
                DayStepper(m: m)
            }
        } else {
            Segments(items: ["Activity", "Gateway"], value: $m.view.historySource).accessibilityLabel("Source")
        }
    }
}

struct History: View {
    @Environment(\.historyLayout) private var layout
    @ObservedObject var m: AppState

    var body: some View {
        let explored = !m.isGateway && m.view.explored
        VStack(spacing: 0) {
            if !explored {
                CalibrationBar(m: m, sources: m.sources)
                Hairline()
            }
            if !m.isGateway {
                HStack(spacing: 8) {
                    Text("Calendar").font(.system(size: 13, weight: .semibold))
                    CalendarRangePicker(m: m)
                    if m.range != nil { Text(m.historyDates).hintLabel().monospacedDigit() }
                    Spacer()
                }.padding(.horizontal, 19).frame(height: layout.height < 820 ? 34 : 38)
                ReportStatus(issue: m.showingCurrentHistory ? nil : m.historyIssue, previous: m.showingPreviousHistory)
            }
            ScrollView {
                if m.isGateway {
                    GatewayHistory(m: m)
                } else if explored {
                    details
                } else {
                    calendar
                }
            }.id(explored)
        }
    }

    private var details: some View {
        VStack(spacing: 0) {
            if let report = m.displayedHours {
                if let usage = report.evaluation { EvaluationUsageBar(usage: usage) }
                KPIs(m: m, report: report, day: true)
                Hairline()
                GeometryReader { g in
                    HStack(spacing: 0) {
                        Trend(m: m, report: report, day: true, inset: layout.dailyInset)
                            .frame(width: g.size.width * 2 / 3)
                        Hairline(vertical: true)
                        RankList(m: m, total: report.total, apps: report.apps, models: report.models, compactMode: true)
                    }
                }.frame(height: layout.daily)
                Hairline()
            } else {
                HistoryPlaceholder(day: true)
            }
            if let rows = m.displayedSessions {
                SessionTable(m: m, report: rows.report, displayedOffset: rows.query.offset)
            }
        }
        .disabled(m.showingPreviousHistory)
        .allowsHitTesting(!m.showingPreviousHistory)
    }

    @ViewBuilder private var calendar: some View {
        if let snapshot = m.displayedRange, let charts = snapshot.charts, let point = m.displayedBreakdown {
            let selection = m.breakdownScope == .range || m.awaitingBreakdown ? nil : point.start..<point.end
            VStack(spacing: 0) {
                let h = snapshot.calendar(period: m.view.period)
                if let usage = h.evaluation { EvaluationUsageBar(usage: usage) }
                KPIs(m: m, report: h, running: m.view.period == "Cumulative" ? charts.running : nil)
                Hairline()
                GeometryReader { g in
                    HStack(spacing: 0) {
                        ActivityCalendar(m: m, report: snapshot, charts: charts, selection: selection)
                            .frame(width: g.size.width * 2 / 3)
                        Hairline(vertical: true)
                        WorkHoursChart(m: m, store: m.workHours)
                    }
                }.frame(height: layout.panel)
                Hairline()
                let count = m.view.historyGroup == "App" ? point.apps.count : point.models.count
                let capacity = min(12 * layout.rank, max(6 * layout.rank, layout.height * 0.38 - 80))
                let visible = min(CGFloat(count) * layout.rank, capacity)
                HStack(spacing: 0) {
                    BreakdownSummary(m: m, point: point)
                        .frame(minHeight: visible + (layout.height < 820 ? 39 : 44) + 35.4, alignment: .top)
                    Color.clear.overlay {
                        HStack(spacing: 0) {
                            Hairline(vertical: true)
                            RankList(m: m, total: point.stats, apps: point.apps, models: point.models)
                                .redacted(reason: m.awaitingBreakdown ? .placeholder : [])
                        }
                    }
                }.fixedSize(horizontal: false, vertical: true)
                Note(
                    text:
                        "Local time · Active minutes count once. Content comes from transcripts. Network shows measured gateway traffic separately."
                ).padding(16)
            }
            .disabled(m.showingPreviousHistory)
            .allowsHitTesting(!m.showingPreviousHistory)
        } else {
            HistoryPlaceholder(day: false)
        }
    }
}

struct BreakdownSummary: View {
    @Environment(\.dashboardWidth) private var width
    @ObservedObject var m: AppState
    let point: Point

    private var first: Date { Date(ms: point.start) }
    private var last: Date { Date(ms: point.end - 1).midnight }
    // The toolbar names the full range, so only the ring needs its dates.
    private var dates: String? {
        switch m.breakdownScope {
        case .range where m.view.historyMetric != "Bytes": nil
        case .day: fullDay(first)
        case .lastDay: "Since " + shortDay(first) + ", " + clockTime(point.start, seconds: false)
        case .range, .week, .lastWeek: historyDate(first) + " – " + historyDate(last)
        }
    }

    var body: some View {
        let stats = point.stats
        let content = m.view.historyMetric == "Bytes"
        VStack(alignment: .leading, spacing: 9) {
            HStack {
                Segments(
                    items: BreakdownScope.tabs.map(\.rawValue),
                    value: Binding(
                        get: { m.breakdownScope.rawValue },
                        set: { if let scope = BreakdownScope(rawValue: $0) { m.showBreakdown(scope) } }))
                Spacer()
                if m.breakdownScope == .week {
                    if first > m.start {
                        Glyph(name: "chevron.left", label: "Previous week") {
                            m.select(first.days(-7), explore: false, scope: .week)
                        }
                    }
                    if last < m.end {
                        Glyph(name: "chevron.right", label: "Next week") {
                            m.select(Date(ms: point.end), explore: false, scope: .week)
                        }
                    }
                }
            }.unredacted()
            if let dates {
                HStack(spacing: 8) {
                    Text(dates).hintLabel()
                    Spacer(minLength: 0)
                    if m.breakdownScope == .day {
                        DayStepper(m: m)
                        Button("Explore day  ›") { m.select(first, explore: true) }
                            .buttonStyle(.plain).foregroundStyle(aqua)
                    }
                }
            }
            // The content ring already shows its logged total.
            if !content {
                Text(formatted(stats, m.view.historyMetric)).font(.system(size: 24, weight: .semibold))
                    .monospacedDigit().fixedSize()
            }
            if m.view.historyMetric == "Tokens" {
                Pair(name: "Input incl. cache", value: number(stats.input))
                Pair(name: "Cache reads", value: number(stats.cached))
                Pair(name: "Cache writes", value: number(stats.written))
                Pair(name: "Output", value: number(stats.output))
            } else {
                ContentMix(stats, listHeight: 162) { Text("Content").font(.system(size: 13, weight: .semibold)) }
            }
            if stats.missing > 0 {
                Text("\(countLabel(stats.missing, "response")) without usage").hintLabel()
            }
            if let note = stats.outputNote { Note(text: note) }
            Hairline()
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 18), GridItem(.flexible())], spacing: 9) {
                if m.view.historyMetric != "Tokens" { Pair(name: "Tokens", value: number(stats.tokens)) }
                Pair(name: "Active time", value: minutes(stats.minutes))
                Pair(name: "Sessions", value: number(stats.threads))
                Pair(name: "Models", value: number(stats.models))
            }.font(.system(size: 12))
        }.redacted(reason: m.awaitingBreakdown ? .placeholder : [])
            .padding(.horizontal, 19).padding(.vertical, 14)
            .frame(width: min(420, max(355, width * 0.31))).frame(minHeight: 235, alignment: .top)
    }
}

private struct HistoryPlaceholder: View {
    @Environment(\.historyLayout) private var layout
    let day: Bool
    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                ForEach(0..<(day ? 4 : 5), id: \.self) { i in
                    if i > 0 { Hairline(vertical: true) }
                    VStack(alignment: .leading, spacing: 12) {
                        RoundedRectangle(cornerRadius: 4).fill(line).frame(width: 86, height: 12)
                        RoundedRectangle(cornerRadius: 5).fill(line).frame(width: 120, height: 24)
                    }.frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 19)
                }
            }.frame(height: layout.kpi(day: day))
            Hairline()
            VStack(spacing: 8) {
                ForEach(0..<7, id: \.self) { _ in
                    RoundedRectangle(cornerRadius: 4).fill(line).frame(height: 20)
                }
            }.padding(.horizontal, 20).frame(height: day ? layout.daily : layout.panel)
            Hairline()
        }.accessibilityHidden(true)
    }
}
