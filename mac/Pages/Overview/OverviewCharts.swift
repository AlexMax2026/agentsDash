import SwiftUI

struct OverviewCharts: View {
    @ObservedObject var m: AppState
    let usage: OverviewReport.Usage
    let scope: OverviewScope
    let tip: HoverTip
    let margin: CGFloat
    let compact, stacked, tight: Bool

    var body: some View {
        let selection = m.view.overview
        let days = OverviewBars(usage.charts.days, edges: scope.days, selection: selection)
        let hours = OverviewBars(usage.charts.hours, edges: scope.hours, selection: selection)
        VStack(spacing: 0) {
            HStack(spacing: tight ? 7 : 10) {
                Text(selection.metric.title + " by " + groupName(selection.grouping.rawValue).lowercased())
                    .font(.system(size: 14, weight: .semibold))
                Spacer(minLength: 0)
                legend(days, selection.metric)
            }.padding(.leading, 19).padding(.trailing, margin).padding(.top, compact ? 5 : 10)
            let arrangement = stacked ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
            arrangement {
                chart("Last 7 days", days, hourly: false)
                Hairline(vertical: !stacked)
                chart("Last 24 hours", hours, hourly: true)
            }
        }.accessibilityElement(children: .contain)
            .accessibilityLabel(selection.metric.title + " by " + groupName(selection.grouping.rawValue).lowercased())
    }

    private func legend(_ bars: OverviewBars, _ metric: OverviewSelection.Metric) -> some View {
        let ranked = bars.ranked
        return ViewThatFits(in: .horizontal) {
            ForEach(Array((0...min(5, ranked.count)).reversed()), id: \.self) { count in
                HStack(spacing: 12) {
                    OverviewLegend(series: ranked.prefix(count).map(\.series))
                    if ranked.count > count {
                        Text("+\(ranked.count - count)").font(.system(size: 12)).foregroundStyle(secondaryInk)
                            .fixedSize().contentShape(Rectangle())
                            .tip(tip) {
                                .init(
                                    "Also in these charts",
                                    ranked.dropFirst(count).map { ($0.series.name, metric.text($0.amount)) },
                                    compact: true)
                            }
                    }
                }
            }
        }
    }

    private func chart(_ title: String, _ bars: OverviewBars, hourly: Bool) -> some View {
        let metric = m.view.overview.metric
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(title).font(.system(size: 14, weight: .semibold))
                Spacer()
                Text(metric.pair(bars.sum(), bars.mirrored ? bars.sum(side: 1) : nil))
                    .font(.system(size: 14, weight: .semibold)).monospacedDigit()
            }.lineLimit(1).frame(height: 24)
            OverviewBarChart(title: title, bars: bars, metric: metric, hourly: hourly, tip: tip) {
                m.openHistory(on: $0.midnight)
            }
        }.padding(.leading, hourly && !stacked ? margin : 19).padding(.trailing, margin)
            .padding(.top, compact ? 4 : 9).padding(.bottom, compact ? 3 : 8)
            .frame(maxWidth: .infinity)
    }
}

extension OverviewSelection.Metric {
    var title: String {
        switch self {
        case .requests: "Messages"
        case .data: "Bytes"
        default: rawValue
        }
    }

    func text(_ value: Double) -> String {
        switch self {
        case .tokens, .requests: compact(Int(value), digits: 3)
        case .cost: dollars(value)
        case .data: shortBytes(Int(value))
        }
    }
    func axis(_ value: Double) -> String { self == .cost ? TrendScale.dollars(value) : text(value) }
    func pair(_ up: Double, _ down: Double?) -> String {
        down.map { "↑ \(text(up))  ↓ \(text($0))" } ?? text(up)
    }
}

struct OverviewBarChart: View {
    let title: String
    let bars: OverviewBars
    let metric: OverviewSelection.Metric
    let hourly: Bool
    let tip: HoverTip
    let open: (Date) -> Void
    @State private var spot: Int?

    // Both sides share one scale. A side with little data keeps a sliver of room instead of a whole step.
    struct Plan {
        static let left: CGFloat = 50, above: CGFloat = 8, below: CGFloat = 22
        let size: CGSize
        let step, top, bottom: Double
        let slot, bar, scale, zero: CGFloat

        init(_ size: CGSize, _ bars: OverviewBars) {
            self.size = size
            let up = bars.peak(), down = bars.mirrored ? bars.peak(side: 1) : 0
            step = axisCeiling(max(up, down) / (bars.mirrored ? 2 : 4))
            top = max(step, (up / step).rounded(.up) * step)
            bottom = !bars.mirrored ? 0 : down < step * 0.4 ? step * 0.4 : (down / step).rounded(.up) * step
            let height = max(1, size.height - Self.above - Self.below)
            scale = height / (top + bottom)
            zero = Self.above + height * top / (top + bottom)
            slot = max(1, (size.width - Self.left) / CGFloat(bars.starts.count))
            bar = min(24, slot * 0.66)
        }

        func x(_ index: Int) -> CGFloat { Self.left + slot * CGFloat(index) }
        func y(_ value: Double) -> CGFloat { zero - value * scale }
        var ticks: [Double] {
            stride(from: 0, through: top + step / 1000, by: step).map { $0 }
                + stride(from: step, through: bottom + step / 1000, by: step).map { -$0 }
        }
    }

    var body: some View {
        GeometryReader { geo in
            let plan = Plan(geo.size, bars)
            ZStack(alignment: .topLeading) {
                Canvas { context, _ in draw(plan, in: context) }.accessibilityHidden(true)
                ForEach(bars.starts.indices, id: \.self) { i in
                    let content = content(i)
                    Button { open(Date(ms: bars.starts[i])) } label: {
                        RoundedRectangle(cornerRadius: 4).fill(spot == i ? secondaryInk.opacity(0.1) : .clear)
                            .contentShape(Rectangle())
                    }.buttonStyle(.plain)
                        .frame(width: plan.slot, height: max(1, geo.size.height - Plan.below + 2))
                        .offset(x: plan.x(i))
                        .onHover { over in if over { spot = i } else if spot == i { spot = nil } }
                        .tip(tip) { content }
                        .accessibilityLabel("Open \(content.title) in History")
                        .accessibilityValue(content.rows.map { $0.name + " " + $0.value }.joined(separator: ", "))
                }
            }
        }.accessibilityElement(children: .contain).accessibilityLabel(title)
    }

    private func content(_ slot: Int) -> HoverTip.Content {
        let date = Date(ms: bars.starts[slot])
        let title = hourly
            ? date.formatted(.dateTime.weekday(.abbreviated)) + " " + clockTime(bars.starts[slot], seconds: false)
            : date.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
        let rows = bars.series.map { item in
            (item.name, bars.value(item, at: slot), bars.mirrored ? bars.value(item, at: slot, side: 1) : nil)
        }.filter { $0.1 > 0 || ($0.2 ?? 0) > 0 }.sorted { $0.1 > $1.1 }
        let total = metric.pair(bars.total(at: slot), bars.mirrored ? bars.total(at: slot, side: 1) : nil)
        return .init(title, [("Total", total)] + rows.map { ($0.0, metric.pair($0.1, $0.2)) }, compact: true)
    }

    private func label(_ slot: Int) -> String? {
        let date = Date(ms: bars.starts[slot]), last = bars.starts.count - 1
        if slot == last { return hourly ? "Now" : "Today" }
        if !hourly { return date.formatted(.dateTime.weekday(.abbreviated)) }
        return slot % 4 == 3 && slot < last - 2 ? date.formatted(.dateTime.hour()) : nil
    }

    private func draw(_ plan: Plan, in context: GraphicsContext) {
        func text(_ value: String, _ point: CGPoint, _ anchor: UnitPoint, size: CGFloat = 11, color: Color = secondaryInk) {
            context.draw(
                Text(value).font(.system(size: size)).monospacedDigit().foregroundStyle(color), at: point, anchor: anchor)
        }
        for value in plan.ticks {
            let y = plan.y(value)
            context.fill(
                [CGRect(x: Plan.left, y: y, width: plan.size.width - Plan.left, height: value == 0 ? 1 : 0.7)], line)
            text(metric.axis(abs(value)), CGPoint(x: Plan.left - 7, y: y), .trailing)
        }
        for slot in bars.starts.indices {
            let left = plan.x(slot) + (plan.slot - plan.bar) / 2
            for side in bars.mirrored ? [0, 1] : [0] {
                stack(slot, side, left, plan, in: context)
            }
            if let label = label(slot) {
                let last = hourly && slot == bars.starts.count - 1
                text(label, CGPoint(x: last ? plan.size.width : plan.x(slot) + plan.slot / 2, y: plan.size.height - 8),
                     last ? .trailing : .center)
            }
        }
        guard bars.mirrored else { return }
        let tight = plan.step * plan.scale < 40
        let x = tight ? 0 : Plan.left - 7, anchor: UnitPoint = tight ? .leading : .trailing
        text("↑", CGPoint(x: x, y: tight ? Plan.above + 16 : plan.zero - 18), anchor, size: 13, color: primaryInk)
        text("↓", CGPoint(x: x, y: tight ? plan.size.height - Plan.below - 7 : plan.zero + 18), anchor, size: 13,
             color: primaryInk)
    }

    private func stack(_ slot: Int, _ side: Int, _ left: CGFloat, _ plan: Plan, in context: GraphicsContext) {
        let parts = bars.series.compactMap { item -> (Color, CGFloat)? in
            let height = bars.height(item, at: slot, side: side) * plan.scale
            return height > 0.4 ? (item.tone.color, height) : nil
        }
        var base: CGFloat = 0
        for (i, (color, full)) in parts.enumerated() {
            let last = i == parts.count - 1
            let height = max(0.8, full - (!last && full > 4 ? 1.5 : 0))
            let y = side == 0 ? plan.zero - base - height : plan.zero + base
            let round = last ? min(4, height, plan.bar / 2) : 0
            let corners = side == 0
                ? RectangleCornerRadii(topLeading: round, topTrailing: round)
                : RectangleCornerRadii(bottomLeading: round, bottomTrailing: round)
            context.fill(
                Path(roundedRect: CGRect(x: left, y: y, width: plan.bar, height: height), cornerRadii: corners),
                with: .color(color))
            base += full
        }
    }
}

struct OverviewControls: View {
    @ObservedObject var m: AppState
    var body: some View {
        HStack(spacing: 10) {
            Segments(
                items: OverviewSelection.Metric.allCases.map(\.rawValue),
                value: Binding(
                    get: { m.view.overview.metric.rawValue },
                    set: { m.view.overview.metric = .init(rawValue: $0) ?? .tokens }),
                title: { OverviewSelection.Metric(rawValue: $0)?.title ?? $0 })
                .accessibilityLabel("Metric")
            Text("by").font(.system(size: 12)).foregroundStyle(secondaryInk)
            Segments(
                items: OverviewSelection.Grouping.allCases.map(\.rawValue),
                value: Binding(
                    get: { m.view.overview.grouping.rawValue },
                    set: { m.view.overview.grouping = .init(rawValue: $0) ?? .model }), title: groupName)
                .accessibilityLabel("Color by")
        }.fixedSize()
    }
}
