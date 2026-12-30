import SwiftUI

// The minute under the pointer. All four charts of the last hour mark it together.
@MainActor
final class HourCursor: ObservableObject {
    @Published var point: Int?
}

// Keep the plotting ceilings aligned even with an empty or single-row Live legend.
struct HourHeader {
    let pageHeight: CGFloat
    private var compact: Bool { pageHeight < 610 }
    var titleHeight: CGFloat { compact ? 20 : 24 }
    var meterHeight: CGFloat { min(21, max(14, pageHeight * 0.024)) }
    var gap: CGFloat { compact ? 5 : 9 }
    var directionHeight: CGFloat { compact ? 16 : 18 }
    var legendHeight: CGFloat {
        meterHeight + gap + titleHeight + directionHeight + HourBars.Layout.peakInset - HourPlot.peakInset
    }
}

// The last hour as 60 points, one per minute. The amount of a peak goes above the plot, the times below it.
struct HourPlot {
    let size: CGSize
    // The value at the upper edge of the plot.
    let top: Double
    static let peakInset: CGFloat = 17
    private let below: CGFloat = 19, right: CGFloat = 5

    var step: CGFloat { (size.width - right) / CGFloat(OverviewPace.points - 1) }
    var plot: CGRect {
        CGRect(x: 0, y: Self.peakInset, width: size.width - right, height: max(1, size.height - Self.peakInset - below))
    }
    func x(_ point: Int) -> CGFloat { step * CGFloat(point) }
    func y(_ value: Double) -> CGFloat { plot.maxY - plot.height * value / top }
    func point(at x: CGFloat) -> Int { min(OverviewPace.points - 1, max(0, Int((x / step).rounded()))) }

    func curve(_ values: [Double]) -> Path {
        Path { path in
            let points = values.enumerated().map { CGPoint(x: x($0.offset), y: y($0.element)) }
            trace(points, in: &path)
        }
    }

    func area(under curve: Path) -> Path {
        guard let last = curve.currentPoint else { return curve }
        var path = curve
        path.addLine(to: CGPoint(x: last.x, y: plot.maxY))
        path.addLine(to: CGPoint(x: 0, y: plot.maxY))
        path.closeSubpath()
        return path
    }

    // The curve never rises above a peak or falls below a low.
    private func trace(_ points: [CGPoint], in path: inout Path) {
        guard let first = points.first else { return }
        path.move(to: first)
        guard points.count > 1 else { return }
        let rises = zip(points, points.dropFirst()).map { $1.y - $0.y }
        let slopes = points.indices.map { i in
            if i == 0 { return rises[0] }
            if i == points.count - 1 { return rises[i - 1] }
            let (a, b) = (rises[i - 1], rises[i])
            return a * b <= 0 ? 0 : 2 * a * b / (a + b)
        }
        for i in rises.indices {
            let (a, b) = (points[i], points[i + 1])
            let third = (b.x - a.x) / 3
            path.addCurve(
                to: b, control1: CGPoint(x: a.x + third, y: a.y + slopes[i] / 3),
                control2: CGPoint(x: b.x - third, y: b.y - slopes[i + 1] / 3))
        }
    }

    func drawAxis(_ time: (Int) -> Int, in context: GraphicsContext) {
        func text(_ value: String, _ x: CGFloat, _ anchor: UnitPoint) {
            context.draw(
                Text(value).font(.system(size: 11)).monospacedDigit().foregroundStyle(secondaryInk),
                at: CGPoint(x: x, y: size.height - 7), anchor: anchor)
        }
        context.fill([CGRect(x: 0, y: plot.maxY, width: size.width, height: 1)], line)
        for point in [0, 20, 40] {
            text(clockTime(time(point), seconds: false), x(point), point == 0 ? .leading : .center)
        }
        text("Now", size.width, .trailing)
    }

    func drawPeak(_ label: String, at point: Int, in context: GraphicsContext) {
        let label = context.resolve(
            Text(label).font(.system(size: 11, weight: .semibold)).monospacedDigit().foregroundStyle(primaryInk))
        let half = label.measure(in: size).width / 2
        context.draw(label, at: CGPoint(x: min(max(x(point), half), size.width - half), y: plot.minY - 9))
    }

    func drawCursor(_ point: Int?, in context: GraphicsContext) {
        guard let point else { return }
        context.fill([CGRect(x: x(point), y: plot.minY, width: 0.7, height: plot.height)], secondaryInk)
    }
}

extension View {
    func hourTip(
        _ tip: HoverTip, _ cursor: HourCursor, pointAt: @escaping (CGFloat) -> Int, origin: CGPoint,
        _ content: @escaping (Int) -> HoverTip.Content
    ) -> some View {
        onContinuousHover(coordinateSpace: .named(HoverTip.space)) { phase in
            guard case .active(let place) = phase else {
                cursor.point = nil
                return tip.hide()
            }
            let next = pointAt(place.x - origin.x)
            if cursor.point != next { cursor.point = next }
            tip.show(content(next), at: place)
        }
    }
}
