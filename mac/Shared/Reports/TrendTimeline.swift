import Foundation

struct TrendTimeline {
    let samples: [Point]
    let positions: [Double]
    let start: Int
    let span: Int

    init(_ report: Report) {
        let points = report.points
        let first = points.first?.start ?? 0
        let duration = max(1, (points.last?.start ?? first) - first)
        samples = points
        start = first
        span = duration
        positions = points.map { Double($0.start - first) / Double(duration) }
    }

    func nearest(_ fraction: Double) -> Int {
        positions.indices.min { abs(positions[$0] - fraction) < abs(positions[$1] - fraction) } ?? 0
    }

    static func rateCeiling(_ peak: Double) -> Double {
        guard peak > 0 else { return 1 }
        let unit = pow(10.0, floor(log10(peak)))
        let steps = [1.25, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]
        return (steps.first { $0 * unit >= peak } ?? 10) * unit
    }
}
