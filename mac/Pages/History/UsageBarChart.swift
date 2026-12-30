import SwiftUI

struct UsageBarChart: View {
    @Environment(\.historyLayout) private var layout
    let bars: UsageBars
    let cumulative: Bool
    let selection: Range<Int>?
    let empty: String
    let totals: RangeTotals
    let date: (Int) -> String
    let pick: (Int) -> Void
    @State private var over: Int?
    @State private var focus: SeriesKey?

    private var baseline: CGFloat { layout.plot - 1 }

    var body: some View {
        let hover = over.flatMap { bars.weeks.indices.contains($0) ? $0 : nil }
        let peak = bars.totals.indices.max { bars.totals[$0] < bars.totals[$1] } ?? 0
        VStack(alignment: .leading, spacing: layout.spacing) {
            VStack(spacing: 0) {
                CalendarAxis(bars.weeks)
                plot(hover, top: bars.totals[peak])
            }
            PlotFooter {
                if bars.keys.isEmpty {
                    Text(empty).hintLabel()
                } else {
                    ActivityKey(items: bars.items(at: hover), showValues: true, focus: $focus)
                }
            } facts: {
                PlotFacts(totals: totals) {
                    if cumulative {
                        reading(bars.totals.count - 1, gain: false)
                    } else if bars.totals[peak] > 0 {
                        Button("Peak week  ·  \(date(bars.weeks[peak].lowerBound))  ↗") { pick(peak) }
                            .buttonStyle(.plain).foregroundStyle(aqua)
                    }
                }
            } reading: {
                if let hover { reading(hover, gain: cumulative) }
            }
        }
    }

    private func reading(_ bar: Int, gain: Bool) -> some View {
        let last = date(bars.weeks[bar].upperBound - 1)
        return HStack(spacing: 14) {
            Text(cumulative ? "Through " + last : date(bars.weeks[bar].lowerBound) + " – " + last)
                .foregroundStyle(secondaryInk)
            Text(bars.metric.text(bars.totals[bar])).fontWeight(.semibold)
            if gain {
                // Sessions and models count once, in the week they first appear.
                let added = bars.totals[bar] - (bar > 0 ? bars.totals[bar - 1] : 0)
                let new = bars.metric == .sessions || bars.metric == .models
                Text("+" + bars.metric.text(added) + (new ? " new" : "") + " that week").foregroundStyle(secondaryInk)
            }
        }
    }

    private func plot(_ hover: Int?, top: Double) -> some View {
        // The tallest bar clears the axis, and so does the date above the highest milestone.
        var unit = (baseline - 8) / max(1, top)
        if let last = bars.milestones.last { unit = min(unit, (baseline - 18) / last.value) }
        let lead = focus.flatMap { bars.keys.contains($0) ? $0 : nil }
        let scale = unit
        let ticks = (cumulative ? bars.milestones.map(\.value) : top > 0 ? [top] : []) + [0]
        return GeometryReader { geo in
            let step = (geo.size.width - CalendarAxis.inset) / CGFloat(bars.weeks.count)
            ZStack(alignment: .topLeading) {
                Canvas { context, size in
                    context.fill(
                        Path(CGRect(x: CalendarAxis.inset, y: baseline, width: size.width, height: 1)),
                        with: .color(line))
                    for i in bars.weeks.indices {
                        draw(i, step: step, unit: scale, lead: lead, hover: hover, in: context)
                    }
                    for mark in bars.milestones { draw(mark, step: step, unit: scale, in: context) }
                }
                ForEach(ticks, id: \.self) { value in
                    Text(bars.tick(value)).font(.system(size: 11)).foregroundStyle(secondaryInk).fixedSize()
                        // A long value grows into the panel padding, away from the bars.
                        .visualEffect { text, box in text.offset(x: min(0, CalendarAxis.inset - 4 - box.size.width)) }
                        .offset(y: min(layout.plot - 14, baseline - value * scale - 7))
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                if case .active(let point) = phase { over = hit(point, step) } else { over = nil }
            }
            .onTapGesture(coordinateSpace: .local) { point in if let i = hit(point, step) { pick(i) } }
        }
        .frame(height: layout.plot)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel((cumulative ? "Cumulative " : "Weekly ") + bars.metric.rawValue.lowercased())
        .accessibilityValue(bars.milestones.map { bars.tick($0.value) + " on " + date($0.time) }.joined(separator: ", "))
        .help((cumulative ? "Lines mark the day the total reached each step. " : "") + "Select a bar for that week.")
    }

    private func hit(_ point: CGPoint, _ step: CGFloat) -> Int? {
        let i = Int(floor((point.x - CalendarAxis.inset) / step))
        return bars.weeks.indices.contains(i) ? i : nil
    }

    private func draw(
        _ i: Int, step: CGFloat, unit: CGFloat, lead: SeriesKey?, hover: Int?, in context: GraphicsContext
    ) {
        guard bars.totals[i] > 0 else { return }
        let gap = min(2.4, step * 0.18)
        let height = max(1, bars.totals[i] * unit)
        let rect = CGRect(
            x: CalendarAxis.inset + CGFloat(i) * step + gap / 2, y: baseline - height, width: step - gap,
            height: height)
        let radius = min(3, rect.width / 3, height)
        let bar = UnevenRoundedRectangle(topLeadingRadius: radius, topTrailingRadius: radius).path(in: rect)
        var inside = context
        inside.clip(to: bar)
        var base = rect.maxY
        for (key, value) in zip(bars.keys, bars.heights(i)) where value > 0 {
            let part = CGRect(x: rect.minX, y: base - value * unit, width: rect.width, height: value * unit)
            inside.opacity = lead == nil || lead == key ? 1 : 0.16
            inside.fill(Path(part), with: .color(key.tone.color), style: FillStyle(antialiased: false))
            if base < rect.maxY && part.height >= 3 {
                inside.opacity = 1
                inside.fill(Path(CGRect(x: part.minX, y: base - 1, width: part.width, height: 1)), with: .color(pane))
            }
            base = part.minY
        }
        if hover == i || selection?.overlaps(bars.weeks[i]) == true {
            context.stroke(bar, with: .color(pane), lineWidth: min(3, step * 0.45))
            context.stroke(bar, with: .color(primaryInk), lineWidth: min(1.5, step * 0.24))
        }
    }

    // The line stops at the first bar that reaches the step. Its date gives way when the line is short.
    private func draw(_ mark: UsageMilestone, step: CGFloat, unit: CGFloat, in context: GraphicsContext) {
        let end = CGPoint(x: CalendarAxis.inset + CGFloat(mark.bar) * step, y: baseline - mark.value * unit)
        let width = end.x - CalendarAxis.inset
        context.fill(
            Path(CGRect(x: CalendarAxis.inset, y: end.y - 0.5, width: width, height: 1)), with: .color(line))
        let first = mark.value == bars.milestones[0].value
        let pace = first ? countLabel(mark.days, "day") : mark.days == 0 ? "same day" : "+" + countLabel(mark.days, "day")
        let when = context.resolve(
            Text(date(mark.time)).font(.system(size: 11, weight: .medium)).foregroundColor(primaryInk))
        let after = context.resolve(Text(pace).font(.system(size: 11)).foregroundColor(secondaryInk))
        let room = CGSize(width: 1000, height: 20)
        let (a, b) = (when.measure(in: room).width, after.measure(in: room).width + 6)
        let corner = CGPoint(x: end.x - 9, y: end.y - 3)
        if a + b + 9 <= width {
            context.draw(after, at: corner, anchor: .bottomTrailing)
            context.draw(when, at: CGPoint(x: corner.x - b, y: corner.y), anchor: .bottomTrailing)
        } else if a + 9 <= width {
            context.draw(when, at: corner, anchor: .bottomTrailing)
        }
        let dot = Path(ellipseIn: CGRect(x: end.x - 4, y: end.y - 4, width: 8, height: 8))
        context.fill(dot, with: .color(primaryInk))
        context.stroke(dot, with: .color(pane), lineWidth: 1.5)
    }
}
