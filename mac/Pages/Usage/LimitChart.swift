import SwiftUI

// What is left of each limit and what was used over the same interval.
//
//     dates      Now, Resets, Full reset
//     curves     100% to 0%, with a mark for each line at Now
//     time       dates or times just below the 0% line
//     drops      of the 7d limit, by interval
//     bars       until now
//     amounts    by interval
struct LimitChart: View {
    let agent: LimitsReport.Agent
    let report: LimitsReport
    let axis: UsageTimeline
    let unit: UsageUnit
    let tip: HoverTip
    let heights: Heights
    @State private var spot: Int?
    @State private var span: ClosedRange<Int>?
    @State private var measuring = false

    // The date and drop rows keep their own space even when the charts have to shrink.
    struct Heights {
        static let top: CGFloat = 18
        static let gap: CGFloat = 3
        let inset, rowHeight, low, bars, bottom, height: CGFloat

        init(availableRow: CGFloat) {
            let compact = availableRow < 196
            inset = compact ? 5 : 12
            let minimum: CGFloat = compact ? 166 : 172
            height = min(314, max(minimum, floor(availableRow) - 2 * inset))
            rowHeight = height >= 200 ? 20 : 17
            let between = 2 * (rowHeight + Self.gap)
            bottom = height - 16
            low = Self.top + ((bottom - Self.top - between) * 0.58).rounded()
            bars = low + between
        }
    }

    struct Plan {
        static let top = Heights.top
        static let mark: CGFloat = 15
        let size: CGSize
        let start, end: Int
        let left, low, bars, bottom: CGFloat
        let strip, drops: CGRect

        // Both units share the time axis. Changing units never moves dates or the selection.
        static func left(width: CGFloat) -> CGFloat { width < 540 ? 48 : 54 }

        init(width: CGFloat, heights: Heights, start: Int, end: Int) {
            (self.start, self.end) = (start, end)
            size = CGSize(width: width, height: heights.height)
            left = Self.left(width: width)
            (low, bars, bottom) = (heights.low, heights.bars, heights.bottom)
            strip = CGRect(x: left, y: low + Heights.gap, width: width - left, height: heights.rowHeight)
            drops = strip.offsetBy(dx: 0, dy: heights.rowHeight)
        }
        func x(_ time: Int) -> CGFloat {
            left + CGFloat(time - start) / CGFloat(max(1, end - start)) * (size.width - left - 1)
        }
        func y(_ used: Double) -> CGFloat { Self.top + (low - Self.top) * used / 100 }
        func time(_ x: CGFloat, until now: Int) -> Int {
            let part = (x - left) / max(1, size.width - left - 1)
            return min(now, max(start, start + Int(part * CGFloat(end - start))))
        }
    }

    var bars: [(start: Int, end: Int, value: Double)] {
        zip(axis.bars, axis.bars.dropFirst()).compactMap { start, end in
            let value = unit.amount(agent.spent(start, end))
            return value > 0 ? (start, end, value) : nil
        }
    }

    var body: some View {
        GeometryReader { geo in
            let plan = Plan(width: geo.size.width, heights: heights, start: axis.start, end: axis.end)
            let origin = geo.frame(in: .named(HoverTip.space)).origin
            ZStack {
                Canvas { context, _ in draw(plan, in: context) }
                Canvas { context, _ in drawPointer(plan, in: context) }
            }
            .contentShape(Rectangle())
            .onContinuousHover(coordinateSpace: .named(HoverTip.space)) { phase in
                guard case .active(let place) = phase else {
                    guard !measuring else { return }
                    (spot, span) = (nil, nil)
                    return tip.hide()
                }
                guard span == nil else { return }
                let x = place.x - origin.x
                if let change = agent.change, let current = agent.running, change.at >= axis.start,
                   abs(plan.x(change.at) - x) <= 4 {
                    spot = change.at
                    return tip.show(change.details(agent.app, current: current), at: place)
                }
                let time = plan.time(x, until: report.now)
                spot = time
                tip.show(values(at: time), at: place)
            }
            .gesture(
                DragGesture(minimumDistance: 3, coordinateSpace: .named(HoverTip.space))
                    .onChanged { drag in
                        let a = plan.time(drag.startLocation.x - origin.x, until: report.now)
                        let b = plan.time(drag.location.x - origin.x, until: report.now)
                        let range = axis.selection(a, b)
                        (measuring, spot, span) = (true, nil, range)
                        tip.show(values(from: range.lowerBound, until: range.upperBound), at: drag.location)
                    }
                    .onEnded { _ in measuring = false })
            .simultaneousGesture(TapGesture().onEnded { span = nil })
        }
        .frame(height: heights.height)
        .onChange(of: axis.end - axis.start) { _, _ in
            (spot, span, measuring) = (nil, nil, false)
            tip.hide()
        }
        .onChange(of: unit) { _, _ in tip.hide() }
        .accessibilityElement().accessibilityLabel(agentName(agent.app) + " limits, " + axis.title)
        .accessibilityValue(summary)
    }

    private var summary: String {
        var parts = agent.left.map {
            let name = $0.models.isEmpty ? "" : $0.models + " "
            return name + limitPeriod($0.minutes) + " limit, " + percentText($0.share) + " left"
        }
        if let size = agent.trend.last?.size {
            parts.append("7d estimate " + unit.text(size.amount))
        }
        return parts.joined(separator: ". ")
    }

    // Keeps texts in a row apart, in the order given and as close to their places as they fit.
    static func spread(
        _ places: [CGFloat], sizes: [CGFloat], gap: CGFloat = 0, in range: ClosedRange<CGFloat>
    ) -> [CGFloat] {
        func step(_ i: Int) -> CGFloat { (sizes[i] + sizes[i + 1]) / 2 + gap }
        func onward(_ places: [CGFloat]) -> [CGFloat] {
            var x = places
            for i in x.indices { x[i] = max(x[i], i == 0 ? range.lowerBound + sizes[i] / 2 : x[i - 1] + step(i - 1)) }
            return x
        }
        func back(_ places: [CGFloat]) -> [CGFloat] {
            var x = places
            for i in x.indices.reversed() {
                x[i] = min(x[i], i == x.count - 1 ? range.upperBound - sizes[i] / 2 : x[i + 1] - step(i))
            }
            return x
        }
        return zip(back(onward(places)), onward(back(places))).map { ($0 + $1) / 2 }
    }

    struct Mark {
        let name, share: String
        let color, textColor: Color
        let used: Double
    }

    // From the most to the least left. A limit without a line has no mark.
    var marks: [Mark] {
        let lines = (agent.main + agent.short + agent.some).filter(\.current)
        let main = agent.left.first(where: \.main)?.models ?? ""
        let found = agent.left.compactMap { left -> (main: Bool, mark: Mark)? in
            guard let end = lines.last(where: { $0.models == left.models && $0.minutes == left.minutes })?.curve.last
            else { return nil }
            let mark = Mark(
                name: left.name(beside: main), share: percentText(left.share), color: left.color(beside: main),
                textColor: left.textColor(beside: main), used: end.used)
            return (left.main, mark)
        }
        return found.sorted { ($0.mark.used, $0.main ? 1 : 0) < ($1.mark.used, $1.main ? 1 : 0) }.map(\.mark)
    }

    private func draw(_ plan: Plan, in context: GraphicsContext) {
        func words(_ value: String, _ color: Color = secondaryInk, strong: Bool = false, size: CGFloat = 11)
            -> GraphicsContext.ResolvedText {
            context.resolve(
                Text(value).font(.system(size: size, weight: strong ? .semibold : .regular)).monospacedDigit()
                    .foregroundStyle(color))
        }
        func width(_ text: GraphicsContext.ResolvedText) -> CGFloat {
            text.measure(in: CGSize(width: CGFloat.infinity, height: .infinity)).width
        }
        func put(_ text: GraphicsContext.ResolvedText, _ x: CGFloat, _ y: CGFloat, _ anchor: UnitPoint = .leading) {
            context.draw(text, at: CGPoint(x: x, y: y), anchor: anchor)
        }
        func rule(
            _ x: CGFloat, _ from: CGFloat, _ until: CGFloat, _ color: Color, _ width: CGFloat, dash: [CGFloat] = [],
            in context: GraphicsContext
        ) {
            let path = Path { $0.addLines([CGPoint(x: x, y: from), CGPoint(x: x, y: until)]) }
            context.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: width, dash: dash))
        }
        let right = plan.size.width, now = plan.x(report.now)

        let marks = marks.map { (mark: $0, share: words($0.share, $0.textColor, strong: true, size: 11.5), name: words($0.name, size: 11.5)) }
        let shares = marks.map { width($0.share) }.max() ?? 0
        let widest = shares + 5 + (marks.map { width($0.name) }.max() ?? 0)
        let first = now + 10 + widest > right ? now - 10 - widest : now + 10
        let heights = Self.spread(
            marks.map { plan.y($0.mark.used) }, sizes: marks.map { _ in Plan.mark }, in: Plan.top - 0.5...plan.low + 2.5)
        var lines = context
        if !marks.isEmpty {
            let room = Path { path in
                for (mark, y) in zip(marks, heights) {
                    let top = max(y - 8, Plan.top + 1), bottom = min(y + 8, plan.low - 0.5)
                    path.addRect(CGRect(x: first - 5, y: top, width: shares + width(mark.name) + 15, height: bottom - top))
                }
            }
            lines.clip(to: room, options: .inverse)
        }

        for used in [0.0, 50, 100] {
            lines.fill([CGRect(x: plan.left, y: plan.y(used), width: right - plan.left, height: 0.7)], line)
            put(words("\(Int(100 - used))%"), plan.left - 6, plan.y(used), .trailing)
        }

        // Nothing is known about tokens after Now.
        context.fill(Path(roundedRect: plan.strip, cornerRadius: 4), with: .color(primaryInk.opacity(0.07)))
        let barTop = plan.drops.maxY
        let used = CGRect(x: plan.left, y: barTop, width: now - plan.left, height: plan.bottom - barTop)
        context.fill([used], aqua.opacity(0.07))
        context.fill([CGRect(x: plan.left, y: plan.bottom, width: now - plan.left, height: 1)], aqua)

        for (from, next) in zip(axis.ticks, axis.ticks.dropFirst()) {
            let x = plan.x(from), room = plan.x(next) - x
            if from != axis.start { rule(x, Plan.top, barTop, line, 0.7, in: lines) }
            let inset = max(2, min(5, (room - 36) / 2))
            let available = room - 2 * inset
            let current = from <= report.now && report.now < next
            let showDay = axis.tick == 1440 || (axis.tick >= 180 && Date(ms: from).midnight.ms == from)
            let name = !showDay ? clockTime(from, seconds: false)
                : room < 52 ? Date(ms: from).formatted(.dateTime.day()) : weekday(from)
            let date = words(name, current ? primaryInk : secondaryInk, strong: current)
            if width(date) <= available { put(date, x + inset, plan.strip.midY) }
            guard from < report.now else { continue }
            let end = min(next, report.now), spent = agent.spent(from, end)
            guard spent.tokens > 0 else { continue }
            if let drop = agent.drop(from, end) {
                let text = drop >= 0.5 ? "−\(Int(drop.rounded()))%" : "<1%"
                let label = words(text, primaryInk, strong: true, size: room < 42 ? 11 : 11.5)
                if width(label) <= available { put(label, x + inset, plan.drops.midY) }
            }
            let amount = words(
                unit == .tokens ? tokenText(spent.tokens) : TrendScale.dollars(spent.usd), aqua, strong: true)
            let value = width(amount) <= available ? amount : words(unit.brief(unit.amount(spent)), aqua, strong: true)
            if width(value) <= available { put(value, x + inset, plan.bottom + 9) }
        }

        let bars = self.bars
        if let most = bars.map(\.value).max() {
            context.fill(bars.map {
                let x = plan.x($0.start), tall = max(1, (plan.bottom - plan.bars) * $0.value / most)
                let end = plan.x($0.end)
                return CGRect(x: x + 0.7, y: plan.bottom - tall, width: max(1, end - x - 1.5), height: tall)
            }, aqua)
            let peak = words(unit.brief(most), aqua, strong: true)
            put(peak, max(width(peak), plan.left - 6), plan.bars + 3, .trailing)
            put(words("0", aqua, strong: true), plan.left - 6, plan.bottom - 3, .trailing)
        }

        lines.clip(to: Path(CGRect(x: plan.left, y: 0, width: right - plan.left, height: plan.size.height)))
        if let current = agent.running {
            let pace = Path {
                $0.addLines([
                    CGPoint(x: plan.x(current.start), y: plan.y(current.baseline)),
                    CGPoint(x: plan.x(current.resets), y: plan.y(100)),
                ])
            }
            lines.stroke(pace, with: .color(secondaryInk), style: StrokeStyle(lineWidth: 1.3, dash: [1.5, 4]))
        }
        for limit in agent.short { draw(limit, shortLimit, 1.6, plan, in: lines) }
        for limit in agent.some { draw(limit, someLimit, 2, plan, in: lines) }
        for limit in agent.main { draw(limit, primaryInk, 3, plan, in: lines) }

        // The names of the dates share a row above the chart. Now stays over its line.
        var dates = agent.credits.compactMap { credit in credit.expires.map { (time: $0, name: credit.title, color: gold) } }
            .filter { $0.time > report.now && $0.time <= axis.end }
        if let resets = agent.left.first(where: \.main)?.resets, resets > report.now {
            dates.append((resets, axis.resetTitle(resets), primaryInk))
        }
        dates.sort { $0.time < $1.time }
        for date in dates where date.time <= axis.end {
            rule(plan.x(date.time) - 0.6, Plan.top, plan.low, date.color, 1.2, dash: [2, 2.5], in: lines)
        }
        let title = words("Now", primaryInk, strong: true)
        if let change = agent.change, change.at >= axis.start {
            let x = plan.x(change.at)
            let label = words(change.transition(agent.app), mauve, strong: true)
            let edge = min(now - width(title) / 2 - 10, max(plan.left + width(label), x - 6))
            if edge - width(label) >= plan.left {
                put(label, edge, Plan.top - 10, .trailing)
                if x - edge > 8 {
                    let leader = Path { path in
                        path.move(to: CGPoint(x: edge + 4, y: 9))
                        path.addLine(to: CGPoint(x: x, y: 9))
                        path.addLine(to: CGPoint(x: x, y: 16))
                    }
                    context.stroke(leader, with: .color(mauve), lineWidth: 1)
                }
            }
            rule(x, 16, plan.low, mauve, 1.4, dash: [3, 3], in: lines)
            rule(x, barTop, plan.bottom, mauve, 1.4, dash: [3, 3], in: lines)
            for used in [change.previous, change.baseline] {
                let dot = Path(ellipseIn: CGRect(x: x - 3.3, y: plan.y(used) - 3.3, width: 6.6, height: 6.6))
                lines.fill(dot, with: .color(mauve))
                lines.stroke(dot, with: .color(pane), lineWidth: 1.2)
            }
        }
        let left = now + width(title) / 2 + 8
        var labels = dates.map { (date: $0, text: words($0.name, $0.color, strong: true)) }
        // The summary already shows credit expiry. Keep the scheduled reset readable in a narrow chart.
        if labels.reduce(CGFloat(-8), { $0 + width($1.text) + 8 }) > right - left {
            labels.removeAll { $0.date.color == gold }
        }
        let places = Self.spread(
            labels.map { plan.x(min($0.date.time, axis.end)) }, sizes: labels.map { width($0.text) },
            gap: 8, in: left...max(right - 3, left))
        for (label, place) in zip(labels, places) { put(label.text, place, Plan.top - 10, .center) }
        rule(now, Plan.top, plan.low, primaryInk, 1, in: context)
        rule(now, barTop, plan.bottom, primaryInk, 1, in: context)
        drawTrend(plan, in: context)
        put(title, now, Plan.top - 10, .center)

        for (mark, y) in zip(marks, heights) {
            let end = CGPoint(x: now, y: plan.y(mark.mark.used))
            let dot = Path(ellipseIn: CGRect(x: end.x - 3.5, y: end.y - 3.5, width: 7, height: 7))
            context.fill(dot, with: .color(mark.mark.color))
            context.stroke(dot, with: .color(pane), lineWidth: 1.3)
            put(mark.share, first + shares, y, .trailing)
            put(mark.name, first + shares + 5, y)
        }
    }

    // Solid where the client reported it and dashed where the tokens fill a gap.
    private func draw(
        _ limit: LimitsReport.Limit, _ color: Color, _ width: CGFloat, _ plan: Plan, in context: GraphicsContext
    ) {
        func place(_ point: LimitsReport.Point) -> CGPoint { CGPoint(x: plan.x(point.time), y: plan.y(point.used)) }
        let curve = limit.curve
        guard limit.end > axis.start, let first = curve.first else { return }
        var run = [place(first)]
        for (i, point) in curve.enumerated().dropFirst() {
            run.append(place(point))
            let next = i + 1 < curve.count ? curve[i + 1].filled : nil
            guard next != point.filled else { continue }
            let path = Path { $0.addLines(run) }
            context.stroke(
                path, with: .color(color),
                style: StrokeStyle(lineWidth: width, lineJoin: .round, dash: point.filled ? [width * 2.4, width * 1.4] : []))
            run = [place(point)]
        }
        // A single report between two gaps would not show.
        for (i, point) in curve.enumerated() where point.met && (i + 1 == curve.count || curve[i + 1].filled) {
            let at = place(point), radius = width * 0.75 + 2.2
            let dot = Path(ellipseIn: CGRect(x: at.x - radius, y: at.y - radius, width: radius * 2, height: radius * 2))
            context.fill(dot, with: .color(color))
        }
        guard let last = curve.last, limit.end <= report.now, !limit.endsAtChange else { return }
        let back = Path { $0.addLines([place(last), CGPoint(x: plan.x(limit.end), y: plan.y(0))]) }
        context.stroke(back, with: .color(color), style: StrokeStyle(lineWidth: min(width, 1.3), dash: [2, 2.5]))
    }

    private func drawPointer(_ plan: Plan, in context: GraphicsContext) {
        if let span {
            let x = plan.x(span.lowerBound)
            let area = CGRect(x: x, y: Plan.top, width: plan.x(span.upperBound) - x, height: plan.bottom - Plan.top)
            context.fill(Path(area), with: .color(secondaryInk.opacity(0.2)))
        } else if let spot {
            context.fill([CGRect(x: plan.x(spot), y: Plan.top, width: 0.7, height: plan.bottom - Plan.top)], secondaryInk)
        }
    }
}
