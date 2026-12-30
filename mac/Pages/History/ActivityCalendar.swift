import SwiftUI

struct ActivityCalendar: View {
    @Environment(\.historyLayout) private var layout
    @ObservedObject var m: AppState
    private let report: Report?
    private let wire: WireSeries?
    private let charts: RangeCharts
    private let points: [Range<Int>]
    private let selection: Range<Int>?
    @State private var over: Int?
    @State private var focus: SeriesKey?

    init(m: AppState, report: Report, charts: RangeCharts, selection: Range<Int>?) {
        self.m = m
        self.report = report
        self.charts = charts
        self.selection = selection
        wire = nil
        points = report.points.map { $0.start..<$0.end }
    }

    init(m: AppState, wire: WireSeries, edges: [Int]) {
        self.m = m
        self.wire = wire
        charts = wire.charts
        selection = m.chosen.ms..<m.chosen.days(1).ms
        report = nil
        points = zip(edges, edges.dropFirst()).map { $0..<$1 }
    }

    private var shift: Int { Date(ms: points[0].lowerBound).daysSinceMonday }
    private var byApp: Bool { m.view.historyGroup == "App" }
    // Gateway traffic is measured in bytes whichever Activity metric was last chosen.
    private var metric: BreakdownOrder.Column {
        wire == nil ? BreakdownOrder.Column(rawValue: m.view.historyMetric) ?? .content : .content
    }
    private var title: String {
        wire != nil ? "Gateway traffic" : metric == .content ? "Logged content in bytes" : m.view.historyMetric
    }
    private var measured: String {
        wire != nil ? "gateway bytes" : metric == .content ? "logged bytes" : m.view.historyMetric.lowercased()
    }
    private var countsModels: Bool { metric == .models && !byApp }
    private var samples: [Double] {
        wire?.values.map(Double.init) ?? report?.points.map { quantity($0.stats, m.view.historyMetric) } ?? []
    }

    private var chart: MetricChart { charts.chart(byApp: byApp, metric) }
    var bars: UsageBars {
        UsageBars(
            m.view.period == "Cumulative" ? chart.cumulative : chart.weekly, weeks: charts.bars, metric: metric,
            byApp: byApp)
    }

    var groups: [HistoryGroups?] { HistoryGroups.list(chart.days) }

    var tallies: [SeriesTally] {
        let days = chart.days
        return days.series.map { SeriesTally($0, names: days.names, byApp: byApp) }
    }

    private var longRange: Bool { m.view.historyRange == .twoYears || m.view.historyRange == .fiveYears }
    private func dateLabel(_ instant: Int) -> String {
        longRange ? historyDate(Date(ms: instant)) : shortDay(Date(ms: instant))
    }

    private func readout(_ i: Int, _ groups: HistoryGroups?, _ total: Double) -> some View {
        let day = Date(ms: points[i].lowerBound)
        let date = longRange ? fullDay(day) : day.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
        let value = wire.map { $0.counts[i] > 0 ? shortBytes($0.values[i]) : "No recorded traffic" }
            ?? report.map { formatted($0.points[i].stats, m.view.historyMetric) } ?? "—"
        let count = wire.map { $0.counts[i] > 0 ? countLabel($0.counts[i], "request") : "Coverage unknown" }
            ?? report.map { countLabel($0.points[i].stats.threads, "session") } ?? "—"
        return HStack(spacing: 7) {
            Text(date).foregroundStyle(secondaryInk)
            Text(value).fontWeight(.semibold)
            if let groups {
                let labels = groups.members.map { SeriesLabel($0.name, byApp: byApp) }
                let names = labels.map(\.text).joined(separator: ", ")
                Text("·").foregroundStyle(secondaryInk)
                if labels.count == 1 {
                    SeriesMark(label: labels[0], color: groups.members[0].tone.color)
                }
                if let high = groups.leadingAmount {
                    Text(names).truncationMode(.middle)
                    Text(metric.text(Double(high)) + (groups.members.count > 1 ? " each" : "")).fontWeight(.medium)
                    if [.tokens, .content].contains(metric) && total > 0 {
                        Text((Double(high) / total).formatted(.percent.precision(.fractionLength(1))))
                            .foregroundStyle(secondaryInk)
                    }
                } else {
                    Text(groups.members.count == 1 ? names : groups.familySummary).truncationMode(.middle)
                }
            } else {
                Text("·   " + count).foregroundStyle(secondaryInk)
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: layout.spacing) {
            header
            if m.view.period == "Daily" {
                daily
            } else {
                UsageBarChart(
                    bars: bars, cumulative: m.view.period == "Cumulative", selection: selection,
                    empty: "No measured \(measured)", totals: totals, date: dateLabel, pick: pick)
            }
        }.padding(layout.padding)
            .onChange(of: points.first?.lowerBound) { _, _ in over = nil }
    }

    private var header: some View {
        HStack(spacing: 12) {
            Text(title).font(.headline).lineLimit(1).fixedSize()
            Spacer(minLength: 0)
            Text("Color by").hintLabel().fixedSize()
            Segments(items: ["App", "Model"], value: $m.view.historyGroup, title: groupName).help(colorHint)
            Segments(items: ["Daily", "Weekly", "Cumulative"], value: $m.view.period).padding(.leading, 4)
        }.frame(height: 27)
    }

    private var totals: RangeTotals {
        if let wire {
            if wire.count == 0 { return RangeTotals(texts: ["No recorded traffic · Coverage unknown"]) }
            return RangeTotals(texts: [
                "↑ \(shortBytes(wire.sent))    ↓ \(shortBytes(wire.received))   ·   \(countLabel(wire.count, "request"))"
            ])
        }
        guard let total = report?.total else { return RangeTotals() }
        if metric == .tokens {
            return RangeTotals(
                texts: ["Cached reads", "Cached"].map {
                    "Input \(compact(total.input))  ·  \($0) \(compact(total.cached))  ·  Output \(compact(total.output))"
                },
                help: "Input includes cache reads and writes. Cache reads count again each time context is reused.")
        }
        guard metric == .content && total.bytes != nil else { return RangeTotals() }
        return RangeTotals(texts: ["↑ \(shortBytes(total.sent))   ↓ \(shortBytes(total.received))"])
    }
    private var colorHint: String {
        if m.view.period != "Daily" { return "Each bar is split by " + (byApp ? "agent." : "the company behind each model.") }
        return countsModels
            ? "Each distinct model adds one band in its family color."
            : "Colors show the \(byApp ? "agent" : "model") with the highest \(measured) each day. Joint leaders share the day."
    }

    private var daily: some View {
        let values = samples
        let colors = groups
        let tallies = tallies
        let levels = chart.days.levels
        let top = Double(chart.days.top)
        let peak = values.indices.max { values[$0] < values[$1] } ?? 0
        let hover = over.flatMap { points.indices.contains($0) ? $0 : nil }
        let lead = focus.flatMap { key in tallies.first { $0.key == key } }
        let members = hover.flatMap { colors[$0]?.members } ?? []
        let ringed = tallies.filter { tally in members.contains { tally.leads($0.name) } }.map(\.key)
        let verb = countsModels ? "used on" : "led"
        // A day with several models has no single hue.
        let tone = hover == nil ? lead?.key.tone : countsModels && members.count > 1 ? nil : members.first?.tone
        return VStack(alignment: .leading, spacing: layout.spacing) {
            VStack(spacing: 0) {
                CalendarAxis(points, lead: shift, rows: 7)
                grid(levels, colors, lead: lead, hover: hover)
            }
            PlotFooter {
                if tallies.isEmpty {
                    Text("No measured \(measured)").hintLabel()
                } else {
                    let items = tallies.map { tally in
                        KeyItem(
                            key: tally.key, amount: Double(tally.days), value: countLabel(tally.days, "day"),
                            detail: ([tally.summary(verb)] + tally.ranked.prefix(12).map { agentName($0.name).known }).joined(separator: "\n"))
                    }
                    ActivityKey(items: items, ringed: Set(ringed), focus: $focus).layoutPriority(1)
                    IntensityBar(
                        shades: (tone ?? .neutral).shades, level: hover.map { levels[$0] },
                        top: metric.text(top),
                        help: "Shade shows the day's total across all groups, capped at the 95th percentile of nonzero days.")
                }
            } facts: {
                PlotFacts(totals: totals) { stats(values, peak: peak) }
            } reading: {
                if let hover {
                    readout(hover, colors[hover], values[hover])
                } else if let lead {
                    Text(lead.summary(verb)).truncationMode(.tail)
                }
            }
        }
    }

    private func stats(_ values: [Double], peak: Int) -> some View {
        HStack(spacing: 7) {
            Text(countLabel(charts.active, "active day"))
            Text("·")
            Text(number(charts.streak) + "-day streak").help("The most days in a row with activity")
            if values[peak] > 0 {
                Text("·")
                Button("Peak \(dateLabel(points[peak].lowerBound))  ↗") { pick(peak) }
                    .buttonStyle(.plain).foregroundStyle(aqua)
            }
        }.foregroundStyle(secondaryInk)
    }

    func pick(_ i: Int) {
        let daily = m.view.period == "Daily"
        let intervals = daily ? points : charts.bars
        guard intervals.indices.contains(i) else { return }
        m.select(Date(ms: intervals[i].lowerBound), explore: false, scope: daily ? .day : .week)
        // Gateway lists one day of traffic, so a week opens on its first day.
        if !daily && wire != nil { m.view.period = "Daily" }
    }

    private func fill(
        _ path: Path, in rect: CGRect, groups: HistoryGroups?, shade: Int, context: GraphicsContext
    ) {
        guard let groups, groups.members.count > 1 else {
            context.fill(path, with: .color((groups?.members.first?.tone ?? .neutral).heat(shade)))
            return
        }
        var clipped = context
        clipped.clip(to: path)
        for (index, member) in groups.members.enumerated() {
            let band = groups.band(index, in: rect)
            clipped.fill(Path(band), with: .color(member.tone.heat(shade)), style: FillStyle(antialiased: false))
            if index > 0 && groups.leadingAmount == nil && band.height >= 4 && member.tone == groups.members[index - 1].tone {
                clipped.fill(Path(CGRect(x: band.minX, y: band.maxY - 0.5, width: band.width, height: 0.5)), with: .color(pane))
            }
        }
    }

    private func grid(
        _ levels: [Int], _ colors: [HistoryGroups?], lead: SeriesTally?, hover: Int?
    ) -> some View {
        let first = shift
        let count = (points.count + first + 6) / 7
        return GeometryReader { geo in
            let cells = WeekGrid(width: geo.size.width, columns: count, rowHeight: layout.row)
            ZStack(alignment: .topLeading) {
                WeekdayNames()
                Canvas { context, _ in
                    for i in levels.indices {
                        let (column, row) = ((i + first) / 7, (i + first) % 7)
                        let rect = cells.rect(column: column, row: row)
                        let p = cells.path(column: column, row: row)
                        let shade = levels[i]
                        var cell = context
                        if let lead, colors[i]?.members.contains(where: { lead.leads($0.name) }) != true {
                            cell.opacity = 0.16
                        }
                        fill(p, in: rect, groups: colors[i], shade: shade, context: cell)
                        if selection?.overlaps(points[i]) == true || hover == i {
                            cells.ring(p, in: context)
                        }
                        if count < 13 && cells.step > 48 {
                            let day = Calendar.current.component(.day, from: Date(ms: points[i].lowerBound))
                            let inkColor = ink(shade >= 3 ? 0 : 0xFFFFFF, shade >= 5 ? 0xFFFFFF : 0)
                            context.draw(
                                Text(String(day)).font(
                                    .system(size: 11, weight: .medium)
                                ).foregroundColor(inkColor), at: .init(x: rect.midX, y: rect.midY))
                        }
                    }
                }.contentShape(Rectangle())
                    .onContinuousHover { p in
                        if case .active(let v) = p { over = day(at: v, cells, first) } else { over = nil }
                    }.onTapGesture(coordinateSpace: .local) { v in if let i = day(at: v, cells, first) { pick(i) } }
                    .accessibilityLabel("Daily activity. Select a day or use the controls below.")
            }
        }.frame(height: layout.plot)
    }
    private func day(at p: CGPoint, _ cells: WeekGrid, _ lead: Int) -> Int? {
        guard let cell = cells.hit(p) else { return nil }
        let i = cell.column * 7 + cell.row - lead
        return points.indices.contains(i) ? i : nil
    }
}
