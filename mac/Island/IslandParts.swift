import SwiftUI

// The island is always black, so these are the dark tones of the app. See SeriesPalette.swift.
extension Color {
    init(rgb: Int) {
        self.init(
            .sRGB, red: Double(rgb >> 16) / 255, green: Double(rgb >> 8 & 255) / 255, blue: Double(rgb & 255) / 255)
    }
    static let islandInk = Color(rgb: 0xF5F5FA)
    static let islandDim = Color(rgb: 0xC2C2CC)
    static let islandGold = Color(rgb: 0xFFD066)
    static let islandAqua = Color(rgb: 0x58E2CB)
}

struct Small: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text).font(.system(size: 11.5, weight: .medium)).monospacedDigit().foregroundStyle(Color.islandDim)
    }
}

struct Message: View {
    let first, second: String
    init(_ first: String, _ second: String) { (self.first, self.second) = (first, second) }

    var body: some View {
        VStack(spacing: 3) {
            Small(first)
            if !second.isEmpty { Small(second) }
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// One path per color keeps the system archive small. Missing readings leave gaps.
struct IslandBars: View {
    let series: [(Color, [Int])]
    let count: Int
    let width, height: CGFloat
    var ceiling: Int? = nil

    var body: some View {
        let values = series.map { Self.group($0.1, count: count) }
        let sums = (0..<count).map { i -> Int in
            if values.contains(where: { $0[i] < 0 }) { return -1 }
            return values.reduce(0) { $0 + $1[i] }
        }
        let peak = CGFloat(max(1, ceiling ?? sums.max() ?? 1))
        ZStack {
            Bars(low: Array(repeating: 0, count: count), high: sums.map { $0 == 0 ? 1 : 0 }, top: height)
                .fill(Color(rgb: 0x868693))
            ForEach(series.indices, id: \.self) { i in
                let low = (0..<count).map { j in values.prefix(i).reduce(0) { $0 + max(0, $1[j]) } }
                let high = (0..<count).map { j in sums[j] < 0 ? 0 : low[j] + values[i][j] }
                Bars(low: low, high: high, top: peak).fill(series[i].0)
            }
        }.frame(width: width, height: height)
    }

    // All columns cover equal spans. A common divisor cancels when a chart scales to its own peak.
    private static func group(_ values: [Int], count: Int) -> [Int] {
        (0..<count).map { index in
            let slice = values[(index * values.count / count)..<((index + 1) * values.count / count)]
            guard !slice.isEmpty, !slice.contains(where: { $0 < 0 }) else { return -1 }
            return slice.reduce(0, +)
        }
    }

    private struct Bars: Shape {
        let low, high: [Int]
        let top: CGFloat
        func path(in rect: CGRect) -> Path {
            let step = rect.width / CGFloat(high.count)
            let gap: CGFloat = step > 10 ? 3 : step > 5 ? 1.5 : 1
            return Path { path in
                for i in low.indices where high[i] > low[i] {
                    let from = rect.height * CGFloat(low[i]) / top
                    let to = rect.height * CGFloat(high[i]) / top
                    path.addRect(CGRect(x: CGFloat(i) * step + gap / 2, y: rect.maxY - to,
                                        width: step - gap, height: to - from))
                }
            }
        }
    }
}

// Drawn marks. A symbol costs the system as much to archive at every update as twenty paths.
struct Mark: View {
    let kind: Kind
    let color: Color
    var size: CGFloat = 15

    enum Kind { case hand, bubble, wave, pause }

    init(_ kind: Kind, color: Color, size: CGFloat = 15) { (self.kind, self.color, self.size) = (kind, color, size) }
    init(_ mood: AgentsScene.Mood, size: CGFloat = 15) {
        switch mood {
        case .needs: self.init(.hand, color: .islandGold, size: size)
        case .done: self.init(.bubble, color: .islandAqua, size: size)
        case .working, .idle, .reading: self.init(.wave, color: .islandDim, size: size)
        case .paused: self.init(.pause, color: .islandDim, size: size)
        }
    }

    var body: some View { Outline(kind: kind).fill(color).frame(width: size, height: size) }

    private struct Outline: Shape {
        let kind: Kind

        func path(in rect: CGRect) -> Path {
            var lines = Path(), solid = Path()
            var width: CGFloat = 1.4
            func line(_ points: (CGFloat, CGFloat)...) {
                lines.addLines(points.map { CGPoint(x: $0.0, y: $0.1) })
            }
            switch kind {
            case .hand:
                width = 1.9
                line((5.1, 8.4), (5.1, 4.3))
                line((7.2, 7.5), (7.2, 2.6))
                line((9.3, 7.5), (9.3, 2.9))
                line((11.4, 8.2), (11.4, 4.6))
                solid.move(to: CGPoint(x: 4.15, y: 7.6))
                solid.addLine(to: CGPoint(x: 12.35, y: 7.6))
                solid.addLine(to: CGPoint(x: 12.35, y: 10.1))
                solid.addCurve(to: CGPoint(x: 8.2, y: 14.4), control1: CGPoint(x: 12.35, y: 12.7), control2: CGPoint(x: 10.6, y: 14.4))
                solid.addCurve(to: CGPoint(x: 4.2, y: 11.9), control1: CGPoint(x: 6.3, y: 14.4), control2: CGPoint(x: 5.1, y: 13.5))
                solid.addLine(to: CGPoint(x: 2.2, y: 9.0))
                solid.addCurve(to: CGPoint(x: 4.15, y: 9.0), control1: CGPoint(x: 2.8, y: 8.2), control2: CGPoint(x: 3.7, y: 8.2))
                solid.closeSubpath()
            case .bubble:
                lines.addRoundedRect(in: CGRect(x: 1.8, y: 2.6, width: 12.4, height: 8.6), cornerSize: CGSize(width: 1.8, height: 1.8))
                solid.addLines([CGPoint(x: 4.2, y: 11), CGPoint(x: 4.2, y: 14.3), CGPoint(x: 8.3, y: 11)])
                solid.closeSubpath()
                line((4.9, 5.8), (11.1, 5.8))
                line((4.9, 8.2), (8.9, 8.2))
            case .wave: line((1, 8.5), (3.6, 8.5), (5.4, 3), (8.4, 13.5), (10.6, 6.5), (11.7, 8.5), (15, 8.5))
            case .pause:
                for x: CGFloat in [4.2, 9] {
                    solid.addRoundedRect(in: CGRect(x: x, y: 3, width: 2.8, height: 10), cornerSize: CGSize(width: 1, height: 1))
                }
            }
            let stroke = StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round)
            let scale = min(rect.width, rect.height) / 16
            return lines.strokedPath(stroke).union(solid)
                .applying(CGAffineTransform(translationX: rect.minX, y: rect.minY).scaledBy(x: scale, y: scale))
        }
    }
}
