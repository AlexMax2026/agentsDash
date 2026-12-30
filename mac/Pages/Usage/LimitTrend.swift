import SwiftUI

extension LimitsReport.TrendSize {
    func changeText(_ unit: UsageUnit) -> String? {
        guard let change = unit == .tokens ? tokenChange : usdChange else { return nil }
        let sign = change < -0.05 ? "−" : change >= 0.05 ? "+" : ""
        return sign + abs(change).formatted(.number.precision(.fractionLength(1))) + "%"
    }
}

extension LimitChart.Plan {
    // Share zero with the bars and leave room for the live marker above the peak.
    func trendY(_ amount: Double, peak: Double) -> CGFloat {
        peak > 0 ? bottom - amount / peak * (bottom - bars) * 0.9 : bottom
    }
}

extension LimitChart {
    // The gold line has its own scale. Only its live value is labeled, beside Now.
    func drawTrend(_ plan: Plan, in context: GraphicsContext) {
        let points = agent.trend
        guard let first = points.firstIndex(where: { $0.time >= axis.start }) else { return }
        // Keep the last known point at the left edge when the chart is zoomed in.
        let start = first > 0 && points[first].time > axis.start ? first - 1 : first
        let visible = points[start...]
        let amounts = visible.lazy.compactMap { $0.size.map { unit.amount($0.amount) } }
        guard let peak = amounts.max() else { return }
        func level(_ size: LimitsReport.TrendSize) -> CGFloat {
            plan.trendY(unit.amount(size.amount), peak: peak)
        }
        let path = Path { path in
            var connected = false
            for point in visible {
                guard let size = point.size else {
                    connected = false
                    continue
                }
                let pos = CGPoint(x: plan.x(max(axis.start, point.time)), y: level(size))
                if connected { path.addLine(to: pos) } else { path.move(to: pos) }
                connected = true
            }
        }
        for (color, weight) in [(pane, 4.0), (gold, 2.0)] {
            context.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: weight, lineCap: .round, lineJoin: .round))
        }
        guard let last = visible.last, last.time == axis.now, let size = last.size else { return }
        let now = plan.x(axis.now), y = level(size)
        let dot = Path(ellipseIn: CGRect(x: now - 3.6, y: y - 3.6, width: 7.2, height: 7.2))
        context.fill(dot, with: .color(gold))
        context.stroke(dot, with: .color(pane), lineWidth: 1.3)
        let value = context.resolve(Text(unit.text(size.amount)).font(.system(size: 12, weight: .semibold))
            .monospacedDigit().foregroundStyle(gold))
        let left = now + 9
        context.draw(value, at: CGPoint(x: left, y: y), anchor: .leading)
        guard let change = size.changeText(unit) else { return }
        let label = context.resolve(Text(change + " · 24h").font(.system(size: 11))
            .monospacedDigit().foregroundStyle(secondaryInk))
        let room = CGSize(width: CGFloat.infinity, height: .infinity)
        let right = left + value.measure(in: room).width + 14
        let fits = right + label.measure(in: room).width < plan.size.width
        let other = y + (y < (plan.bars + plan.bottom) / 2 ? 15 : -15)
        context.draw(label, at: CGPoint(x: fits ? right : left, y: fits ? y : other), anchor: .leading)
    }
}
