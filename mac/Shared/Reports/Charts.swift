import SwiftUI

private let accent = [aqua, mauve, peach, gold, sky]
private func curve(_ values: [Double], positions: [Double], size: CGSize, scale: TrendScale) -> Path {
    var p = Path()
    var prev = CGPoint.zero
    for (i, n) in values.enumerated() {
        let pt = CGPoint(
            x: size.width * positions[i], y: size.height * (1 - scale.fraction(n)))
        if i == 0 {
            p.move(to: pt)
        } else {
            let m = (pt.x + prev.x) / 2
            p.addCurve(to: pt, control1: CGPoint(x: m, y: prev.y), control2: CGPoint(x: m, y: pt.y))
        }
        prev = pt
    }
    return p
}
struct Spark: View {
    let values: [Double], color: Color
    let positions: [Double]
    var bars = false
    @State private var livePeak = 0.0
    var body: some View {
        let peak = values.max() ?? 0
        let maxValue = bars ? peak : max(peak, livePeak)
        Canvas { ctx, size in
            if peak <= 0 {
                var p = Path()
                p.move(to: .init(x: 0, y: size.height / 2))
                p.addLine(to: .init(x: size.width, y: size.height / 2))
                ctx.stroke(p, with: .color(line), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
            } else if bars {
                let width = size.width / CGFloat(max(1, values.count))
                for (i, v) in values.enumerated() {
                    let h = max(1, v / maxValue * size.height)
                    ctx.fill(
                        Path(
                            roundedRect: CGRect(
                                x: Double(i) * width, y: size.height - h, width: width * 0.66, height: h),
                            cornerRadius: 1), with: .color(color))
                }
            } else {
                let p = curve(values, positions: positions, size: size, scale: TrendScale(top: max(maxValue, 0.01)))
                ctx.stroke(
                    p, with: .color(color), style: StrokeStyle(lineWidth: 1.65, lineCap: .round, lineJoin: .round))
                var area = p
                area.addLine(to: CGPoint(x: size.width, y: size.height))
                area.addLine(to: CGPoint(x: (positions.first ?? 0) * size.width, y: size.height))
                area.closeSubpath()
                ctx.fill(
                    area,
                    with: .linearGradient(
                        Gradient(colors: [color.opacity(0.15), .clear]), startPoint: .zero,
                        endPoint: .init(x: 0, y: size.height)))
            }
        }.accessibilityHidden(true)
            .onChange(of: peak, initial: true) { _, value in
                if !bars && value > livePeak { livePeak = value }
            }
    }
}
struct MetricCard: View {
    let title, icon: String
    let value: String
    let color: Color
    var note: String?
    var active = false
    var spark: Spark?
    var dense = false
    var gap: CGFloat = 9

    var body: some View {
        let parts = value.split(separator: " ", maxSplits: 1)
        let figure = HStack(alignment: .firstTextBaseline, spacing: dense ? 3 : 5) {
            Text(String(parts.first ?? "—")).font(.system(size: dense ? 20 : 24, weight: .semibold)).monospacedDigit()
            if parts.count == 2 {
                Text(String(parts[1])).foregroundStyle(secondaryInk).font(.system(size: dense ? 13 : 14, weight: .medium))
            }
        }.fixedSize()
        VStack(alignment: .leading, spacing: gap) {
            HStack(spacing: 8) {
                Image(systemName: icon).foregroundStyle(color)
                Text(title).foregroundStyle(active ? aqua : primaryInk).lineLimit(1)
            }.font(.system(size: 13, weight: .semibold))
            ViewThatFits(in: .horizontal) {
                if let spark {
                    HStack(spacing: 4) {
                        figure
                        Spacer(minLength: 6)
                        spark.frame(minWidth: dense ? 34 : 40, idealWidth: dense ? 34 : 40, maxWidth: 112).frame(height: 26)
                    }
                }
                figure.frame(maxWidth: .infinity, minHeight: 26, alignment: .leading)
            }
            if let note { Text(note).hintLabel().lineLimit(1).minimumScaleFactor(0.92) }
        }
    }
}
struct KPIs: View {
    @Environment(\.dashboardWidth) private var width
    @Environment(\.historyLayout) private var layout
    @ObservedObject var m: AppState
    let report: Report
    var day = false
    // Running totals by day, in place of the amounts of each interval.
    var running: [String: [Int?]]?
    var keys: [String] { ["Bytes", "Tokens", "Active time", "Sessions"] + (day ? [] : ["Models used"]) }
    private let icons = [
        "arrow.up.arrow.down", "shippingbox", "clock", "point.3.connected.trianglepath.dotted", "square.stack.3d.up",
    ]
    func samples(_ key: String, _ timeline: TrendTimeline) -> [Double] {
        let reached = BreakdownOrder.Column(rawValue: key).flatMap { running?[$0.chartKey] }
        let a = reached?.map { Double($0 ?? 0) } ?? timeline.samples.map { quantity($0.stats, key) }
        let limit = 18
        let step = max(1, (a.count + limit - 1) / limit)
        return stride(from: 0, to: a.count, by: step).map { i in a[i..<min(a.count, i + step)].max() ?? 0 }
    }
    func card(_ key: String, _ i: Int, _ timeline: TrendTimeline) -> some View {
        let s = report.total
        let active = (day ? m.view.dayMetric : m.view.historyMetric) == key
        return MetricCard(
            title: key == "Bytes" ? "Logged content" : key, icon: icons[i], value: formatted(s, key), color: accent[i], note: day ? note(key) : nil,
            active: active,
            spark: Spark(values: samples(key, timeline), color: accent[i], positions: timeline.positions, bars: true),
            dense: !day && width < 1060, gap: layout.height < 820 ? 6 : 9
        )
        .padding(.horizontal, 19).frame(maxWidth: .infinity).frame(height: layout.kpi(day: day))
        .background(active ? aqua.opacity(0.07) : .clear)
        .overlay(alignment: .bottom) { if active { Rectangle().fill(aqua).frame(height: 2) } }
        .contentShape(Rectangle())
        .help(helpText(key))
    }
    private func note(_ key: String) -> String {
        let s = report.total
        return switch key {
        case "Bytes": "↑ \(shortBytes(s.sent))   ↓ \(shortBytes(s.received))"
        case "Tokens": "\(compact(s.input)) in  ·  \(compact(s.output)) out"
        case "Active time": "Unique active minutes"
        default: "\(countLabel(s.responses,"response")) · \(countLabel(s.models,"model"))"
        }
    }
    func helpText(_ k: String) -> String {
        switch k {
        case "Bytes":
            "Visible transcript bytes, including encoded attachments. Excludes network overhead and unobserved payloads."
        case "Tokens":
            "Reported usage. Cache reads \(number(report.total.cached)) · writes \(number(report.total.written)). \(countLabel(report.total.missing,"response")) without usage. \(report.total.outputNote ?? "")"
        case "Active time": "Each minute containing an event counts once, even if sessions overlap."
        default: k
        }
    }
    var body: some View {
        let timeline = TrendTimeline(report)
        HStack(spacing: 0) {
            ForEach(Array(keys.enumerated()), id: \.offset) { i, k in
                if i > 0 { Hairline(vertical: true) }
                Button {
                    m.view.historyMetric = k
                } label: {
                    card(k, i, timeline)
                }.buttonStyle(.plain)
            }
        }.fixedSize(horizontal: false, vertical: true)
    }
}
struct Series: Identifiable {
    let name: String, label: SeriesLabel, values: [Double], color: Color
    var id: String { name }
    let total: Double
    var tone: SeriesTone?
}
struct ChartLegend: View {
    let entries: [LegendEntry]
    var showValues = true
    var unit = ""
    @State private var expanded = false

    private func item(_ entry: LegendEntry, value: Bool) -> some View {
        HStack(spacing: 5) {
            SeriesMark(label: entry.label, color: entry.color)
            Text(entry.label.text).foregroundStyle(secondaryInk).lineLimit(1).truncationMode(.middle)
            if value { Text(entry.value).monospacedDigit().fixedSize() }
        }
        .help([entry.name, entry.value, unit].filter { !$0.isEmpty }.joined(separator: " "))
        .accessibilityElement(children: .combine)
    }

    private func row(_ entries: ArraySlice<LegendEntry>, values: Bool) -> some View {
        HStack(spacing: 12) {
            ForEach(entries) { entry in item(entry, value: values) }
        }
    }

    func overflow(_ extra: [LegendEntry]) -> some View {
        let rows = Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 12) {
            ForEach(extra) { entry in
                GridRow {
                    item(entry, value: false)
                    Text(entry.value).monospacedDigit().fixedSize().gridColumnAlignment(.trailing)
                }
            }
        }.font(.system(size: 12)).padding(15)
        return ViewThatFits(in: .vertical) {
            rows.fixedSize(horizontal: false, vertical: true)
            ScrollView { rows }.scrollBounceBehavior(.basedOnSize)
        }
        .frame(maxWidth: 480, maxHeight: 320)
        .fixedSize(horizontal: true, vertical: false)
    }

    var body: some View {
        let sections = LegendEntry.sections(entries)
        let visible = sections.visible[...]
        let extra = sections.extra
        HStack(spacing: 10) {
            ViewThatFits(in: .horizontal) {
                if showValues { row(visible, values: true).fixedSize() }
                if unit.isEmpty { row(visible, values: false).fixedSize() }
                VStack(alignment: .leading, spacing: 5) {
                    row(visible.prefix(2), values: showValues)
                    if visible.count > 2 { row(visible.dropFirst(2), values: showValues) }
                }
            }
            if !extra.isEmpty {
                Button {
                    expanded.toggle()
                } label: {
                    HStack(spacing: 4) {
                        Text("+\(extra.count) more")
                        Image(systemName: "chevron.down").font(.system(size: 11, weight: .medium))
                    }.foregroundStyle(aqua).contentShape(Rectangle())
                }
                .buttonStyle(.plain).fixedSize()
                .popover(isPresented: $expanded) { overflow(extra) }
            }
        }.font(.system(size: 12)).frame(maxWidth: .infinity, alignment: .leading)
    }
}

// The hours of one day in History, or one session over its own span in Sessions.
struct Trend: View {
    @ObservedObject var m: AppState
    let report: Report
    var day = false
    var inset: CGFloat = 14
    var compactInset = false
    // A session with subagents: what each part used, stacked in this order, in place of the two directions.
    var parts: [Series]?
    var cache: CacheTrend?
    @State var hover: Double?
    @State private var liveCeiling = 0.0
    var groupedBars: Bool { day && ["Sessions", "Active time"].contains(key) }
    var key: String { day ? m.view.hourlyKey : "Tokens" }
    var isBytes: Bool { ["Bytes", "Sent", "Received"].contains(key) }
    private var piled: Bool { !day && parts != nil }
    // Stacked parts keep a linear scale, so the parts add up on screen.
    var logarithmic: Bool { !day && !piled && m.view.sessionChart.logarithmic }
    // Byte rates are per second. Token rates are per minute.
    private var rateUnit: (name: String, seconds: Double) { isBytes ? ("s", 1) : ("min", 60) }
    var factor: Double {
        if day { return 1 }
        guard let p = report.points.first else { return 1 }
        return max(1, Double(p.end - p.start) / 1000) / rateUnit.seconds
    }
    func tracks(_ a: [Point]) -> [Series] {
        if piled, let parts { return parts }
        if !day {
            let keys = ["Input", "Output"]
            return keys.enumerated().map { i, k in
                return Series(
                    name: k, label: SeriesLabel(text: k, logo: nil), values: a.map { quantity($0.stats, k) },
                    color: i == 0 ? mainAgentTint : subagentTint,
                    total: quantity(report.total, k))
            }
        }
        let byApp = m.view.historyGroup == "App"
        let names = (byApp ? report.apps : report.models).sorted { $0.name < $1.name }
        return names.map { grp in
            let values = a.map { p -> Double in
                guard let z = (byApp ? p.apps : p.models).first(where: { $0.name == grp.name }) else { return 0 }
                return quantity(z.stats, key)
            }
            let tone = m.tone(grp.name, byApp: byApp)
            return Series(
                name: agentName(grp.name).known, label: SeriesLabel(grp.name, byApp: byApp), values: values, color: tone.color,
                total: quantity(grp.stats, key), tone: tone)
        }
    }
    func label(_ v: Double) -> String {
        if isBytes { return shortBytes(Int(v)) }
        if key == "Active time" { return minutes(Int(v)) }
        return compact(Int(v))
    }
    func grid(_ v: Double) -> String {
        let value = v / factor
        if key == "Active time" { return minutes(Int(value.rounded())) }
        if 0 < value && value < 1 {
            return value.formatted(.number.precision(.significantDigits(1...2))) + (isBytes ? " B" : "")
        }
        if isBytes { return shortBytes(Int(value.rounded())) }
        return compact(Int(value.rounded()))
    }

    func readout(_ name: String, _ value: Double) -> String {
        (day && !groupedBars ? "" : name + "  ") + grid(value) + (day ? "" : "/" + rateUnit.name)
    }
    var body: some View {
        let timeline = TrendTimeline(report)
        let lines = tracks(timeline.samples)
        return VStack(alignment: .leading, spacing: inset - 4) {
            HStack(spacing: 10) {
                if day {
                    Text((key == "Bytes" || isBytes ? "Logged content" : key) + " per hour").font(
                        .system(size: 14, weight: .semibold))
                    if m.view.dayMetric == "Bytes" { Segments(items: ["Total", "Sent", "Received"], value: $m.view.segment) }
                } else {
                    Caption(name: "Usage", icon: "chart.xyaxis.line")
                    Text("tok/min").hintLabel().fixedSize()
                    if !piled { LogarithmicToggle(on: $m.view.sessionChart.logarithmic) }
                }
                Spacer(minLength: 3)
                if let cache {
                    HStack(spacing: 5) {
                        Capsule().frame(width: 18, height: 2)
                        Text("Cache hit rate " + share(cache.total))
                    }.foregroundStyle(aqua).font(.system(size: 12, weight: .medium)).monospacedDigit().lineLimit(1)
                }
                if day {
                    Text("Group by").hintLabel()
                    Segments(items: ["App", "Model"], value: $m.view.historyGroup, title: groupName)
                }
            }
            HStack(spacing: compactInset ? 8 : 12) {
                ChartLegend(
                    entries: lines.map {
                        LegendEntry(
                            name: $0.name, label: $0.label, color: $0.color, value: label($0.total),
                            amount: $0.total, tone: $0.tone)
                    },
                    showValues: !day)
                if groupedBars { Text("Per group · may overlap").hintLabel().fixedSize() }
            }.frame(minHeight: 19)
            if report.total.events == 0 || timeline.samples.isEmpty {
                Blank(title: "No activity in this range", reason: "Choose a wider range or clear a filter.", compact: true).frame(
                    maxHeight: .infinity)
            } else if key == "Tokens" && report.total.tokens == nil || isBytes && report.total.bytes == nil {
                Blank(title: "No measurement reported", reason: "The matched events contain no values for this metric.", compact: true)
                    .frame(maxHeight: .infinity)
            } else {
                plot(lines, timeline)
            }
        }.padding(.horizontal, compactInset ? 14 : 19).padding(.vertical, inset)
    }
    func plot(_ lines: [Series], _ timeline: TrendTimeline) -> some View {
        let points = timeline.samples
        let n = points.count
        // A stack is as high as the hour's total, which counts a message of several models once.
        let stacked = day && !groupedBars
        let envelope = points.indices.map { i in
            if stacked { return quantity(points[i].stats, key) }
            if !day { return lines.reduce(0) { $0 + $1.values[i] } }
            return lines.map { $0.values[i] }.max() ?? 0
        }
        let peak = envelope.indices.max { envelope[$0] < envelope[$1] } ?? 0
        let maximum = envelope[peak]
        let ceiling = TrendTimeline.rateCeiling(maximum / factor)
        let top = day ? max(1, maximum * 1.1) : max(liveCeiling, ceiling) * factor
        let minimum = logarithmic ? lines.lazy.flatMap(\.values).filter { $0 > 0 }.min() : nil
        let scale = TrendScale(top: top, factor: factor, minimum: minimum)
        func pick(_ fraction: Double) -> Int {
            min(n - 1, max(0, Int(floor(fraction * Double(n)))))
        }
        let cursor = hover.map(pick) ?? peak
        let maxLine = lines.max { $0.values[cursor] < $1.values[cursor] }
        let showReading = hover != nil || (day && envelope[cursor] > 0)
        let point = points[cursor]
        let dated = !day && timeline.span > 86_400_000
        let time = (dated ? shortDay(Date(ms: point.start)) + "  " : "") + clockTime(point.start, seconds: !day && !dated)
        let reading = !day && lines.count > 1
            ? lines.map { readout($0.label.text, $0.values[cursor]) }.joined(separator: "  ·  ")
            : readout(maxLine?.label.text ?? "", envelope[cursor])
        let hit = cache.map { "Hit " + share($0.values[cursor]) + "  ·  " } ?? ""
        let tip = "\(time)  ·  \(hit)\(reading)" + (day ? "  ↗" : "")
        return GeometryReader { geo in
            let width = max(10, geo.size.width - (cache == nil ? 68 : 107))
            // History keeps its persistent reading above the bars. Sessions show it only on hover.
            let plotTop: CGFloat = day ? 32 : 8
            let height = max(10, geo.size.height - plotTop - 22)
            let tipHalfWidth = min(width / 2, 170)
            // Keep adjacent labels distinct even on very short sessions.
            let seconds = !day && timeline.span < 300_000
            let units = day ? n - 1 : timeline.span / (dated ? 86_400_000 : seconds ? 1000 : 60_000)
            let spacing: CGFloat = seconds ? 62 : dated ? 52 : 42
            let steps = max(0, min(5, units, Int((width - 29) / spacing)))
            let x = (CGFloat(cursor) + 0.5) * width / CGFloat(n)
            ZStack(alignment: .topLeading) {
                ForEach(0..<5, id: \.self) { i in
                    Text(grid(scale.tick(i))).font(.system(size: 11)).monospacedDigit().foregroundStyle(
                        secondaryInk
                    )
                    .lineLimit(1).fixedSize().frame(width: 57, alignment: .trailing).offset(y: plotTop - 6 + height * CGFloat(i) / 4)
                }
                if let cache {
                    ForEach(0..<3, id: \.self) { i in
                        Text(share(1 - (1 - cache.lower) * Double(i) / 2, digits: 0))
                            .font(.system(size: 11)).monospacedDigit().foregroundStyle(aqua)
                            .fixedSize().offset(x: 70 + width, y: plotTop - 6 + height * CGFloat(i) / 2)
                    }
                }
                Canvas { ctx, size in
                    for i in 0...4 {
                        let y = size.height * CGFloat(i) / 4
                        var p = Path()
                        p.move(to: .init(x: 0, y: y))
                        p.addLine(to: .init(x: size.width, y: y))
                        ctx.stroke(p, with: .color(line), style: StrokeStyle(lineWidth: 0.7, dash: [3, 4]))
                    }
                    if day {
                        let w = size.width / CGFloat(n)
                        for i in 0..<n {
                            var y = size.height
                            let sum = lines.reduce(0.0) { $0 + $1.values[i] }
                            let fit = stacked && sum > 0 ? envelope[i] / sum : 1
                            let bw = groupedBars ? w * 0.76 / CGFloat(max(1, lines.count)) : w * 0.68
                            for (index, s) in lines.enumerated() {
                                let h = s.values[i] * fit / top * size.height
                                y = groupedBars ? size.height - h : y - h
                                let left = CGFloat(i) * w + (groupedBars ? w * 0.12 + bw * CGFloat(index) : w * 0.16)
                                if h > 0 {
                                    ctx.fill(
                                        Path(
                                            roundedRect: .init(x: left, y: y, width: bw, height: h),
                                            cornerRadius: groupedBars ? 0.5 : 2), with: .color(s.color))
                                }
                            }
                        }
                    } else {
                        let w = size.width / CGFloat(n)
                        for i in 0..<n {
                            var base = 0.0
                            let x = (CGFloat(i) + 0.5) * w
                            for s in lines where s.values[i] > 0 {
                                let low = size.height * (1 - scale.fraction(base))
                                base += s.values[i]
                                let high = size.height * (1 - scale.fraction(base))
                                ctx.fill(
                                    Path(
                                        roundedRect: .init(
                                            x: x - w * 0.36, y: high, width: max(1, w * 0.72), height: max(0.5, low - high)),
                                        cornerRadius: 1), with: .color(s.color))
                            }
                        }
                        cache?.draw(in: &ctx, size: size)
                    }
                    if showReading {
                        var p = Path()
                        p.move(to: .init(x: x, y: 0))
                        p.addLine(to: .init(x: x, y: size.height))
                        ctx.stroke(p, with: .color(secondaryInk), style: .init(lineWidth: 0.8, dash: [3, 4]))
                        let y = size.height * (1 - scale.fraction(envelope[cursor]))
                        ctx.fill(
                            Path(ellipseIn: .init(x: x - 4, y: y - 4, width: 8, height: 8)),
                            with: .color(maxLine?.color ?? aqua))
                    }
                }.frame(width: width, height: height).contentShape(Rectangle())
                    .onContinuousHover { phase in
                        if case .active(let p) = phase { hover = p.x / width } else { hover = nil }
                    }.onTapGesture(coordinateSpace: .local) { p in
                        if day { m.drill(points[pick(p.x / width)]) }
                    }
                    .offset(x: 65, y: plotTop)
                if showReading {
                    Button {
                        m.drill(points[cursor])
                    } label: {
                        Text(tip).font(.system(size: 11.5, weight: .medium)).lineLimit(day ? 1 : 2).padding(.horizontal, 8)
                            .padding(.vertical, 4).modifier(FloatingGlass())
                    }.buttonStyle(.plain).allowsHitTesting(day).frame(maxWidth: 2 * tipHalfWidth).position(
                        x: 65 + min(width - tipHalfWidth, max(tipHalfWidth, x)), y: day ? 12 : 16)
                }
                ForEach(0...steps, id: \.self) { i in
                    let divisor = max(1, steps)
                    let k = (n - 1) * i / divisor
                    let stamp = day ? points[k].start : timeline.start + timeline.span * i / divisor
                    let mark = dated ? shortDay(Date(ms: stamp))
                        : clockTime(stamp, seconds: seconds)
                    Text(mark).font(.system(size: 11)).foregroundStyle(
                        secondaryInk
                    ).monospacedDigit()
                        .position(x: 65 + CGFloat(i) / CGFloat(divisor) * (width - 29) + 12, y: height + plotTop + 14)
                }
            }
        }.onChange(of: ceiling, initial: true) { _, value in
            if !day && maximum > 0 && value > liveCeiling { liveCeiling = value }
        }
    }
}

// Ratios use the selected input counts, never an average of agent percentages.
struct CacheTrend {
    let values: [Double?]
    let total: Double?
    let lower: Double

    init(_ report: Report, part: SessionPart) {
        if let sub = report.subagents, part != .whole {
            let byStart = Dictionary(sub.points.map { ($0.start, $0.stats) }, uniquingKeysWith: { first, _ in first })
            total = (part == .main ? report.total.without(sub.total) : sub.total).cachedShare
            values = report.points.map { point in
                let other = byStart[point.start]
                if part == .subagents { return other?.cachedShare }
                return (other.map { point.stats.without($0) } ?? point.stats).cachedShare
            }
        } else {
            total = report.total.cachedShare
            values = report.points.map { $0.stats.cachedShare }
        }
        lower = min(0.9, floor((values.compactMap { $0 }.min() ?? 1) * 10) / 10)
    }

    func draw(in context: inout GraphicsContext, size: CGSize) {
        var path = Path()
        var connected = false
        for (i, value) in values.enumerated() {
            guard let value else { connected = false; continue }
            let point = CGPoint(x: (Double(i) + 0.5) * size.width / Double(values.count),
                                y: (1 - value) * size.height / (1 - lower))
            if connected {
                path.addLine(to: point)
            } else {
                path.move(to: point)
                if i + 1 == values.count || values[i + 1] == nil {
                    context.fill(Path(ellipseIn: CGRect(x: point.x - 2, y: point.y - 2, width: 4, height: 4)), with: .color(aqua))
                }
            }
            connected = true
        }
        context.stroke(path, with: .color(pane), style: StrokeStyle(lineWidth: 4, lineJoin: .round))
        context.stroke(path, with: .color(aqua), style: StrokeStyle(lineWidth: 2, lineJoin: .round))
    }
}
