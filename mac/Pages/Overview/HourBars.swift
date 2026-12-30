import SwiftUI

struct LoadScale {
    static let ice = ink(0x91F8FF, 0x007382)
    static let cyan = ink(0x1EC9FF, 0x0063A3)
    static let processor = LoadScale(normal: 0.20, elevated: 0.60, high: 0.85)
    static let memory = LoadScale(normal: 0.40, elevated: 0.75, high: 0.90)
    static let power = LoadScale(normal: 10, elevated: 25, high: 45)
    static let thermal = LoadScale(normal: 50, elevated: 75, high: 90)

    let normal, elevated, high: Double

    func color(_ value: Double) -> Color {
        if value < normal { return Self.ice }
        if value < elevated { return Self.cyan }
        return value < high ? gold : danger
    }

    // Mirror the processor meter's color boundaries above and below the time axis.
    // Only the red region stretches for peaks beyond the usual range.
    func barFraction(_ value: Double, peak: Double) -> Double {
        let cyan = Self.processor.normal, yellow = Self.processor.elevated, red = Self.processor.high
        if value < normal { return cyan * value / normal }
        if value < elevated { return cyan + (yellow - cyan) * (value - normal) / (elevated - normal) }
        let slope = (red - yellow) / (high - elevated)
        if value < high { return yellow + (value - elevated) * slope }
        let ceiling = max(peak, high + (1 - red) / slope)
        return red + (1 - red) * (value - high) / (ceiling - high)
    }
}

// Opposite directions always have the same space. Transfers also share a scale.
// Power and temperature each have a scale in their own units.
struct HourBars {
    enum Kind: String { case power = "Power", disk = "Disk", network = "Network" }

    struct Band {
        enum Style { case load(LoadScale), transfer(SeriesTone) }

        let label: String
        let style: Style
        let values: [Double?]
        let peak: Int?
        let value: (MacHour.Minute) -> Double?
        let format: (Double) -> String

        init(_ label: String, _ style: Style, _ hour: MacHour, _ value: @escaping (MacHour.Minute) -> Double?,
             _ format: @escaping (Double) -> String) {
            self.label = label
            self.style = style
            self.value = value
            self.format = format
            let values = hour.minutes.map { $0.flatMap(value) }
            self.values = values
            peak = values.indices.filter { values[$0] != nil }.max { (values[$0] ?? 0) < (values[$1] ?? 0) }
        }

        var high: Double? { peak.flatMap { values[$0] } }
        func amount(_ minute: MacHour.Minute?) -> String? { minute.flatMap(value).map(format) }

        func ink(_ reading: Double?) -> Color {
            switch style {
            case .load(let scale): reading.map(scale.color) ?? secondaryInk
            case .transfer(let tone): tone.color
            }
        }
    }

    let kind: Kind
    let upper, lower: Band

    init(_ kind: Kind, _ hour: MacHour) {
        self.kind = kind
        switch kind {
        case .power:
            upper = Band("System", .load(.power), hour, \.watts) { $0.formatted(.number.precision(.fractionLength(1))) + " W" }
            lower = Band("Thermal", .load(.thermal), hour, \.temperature) { "\(Int($0.rounded())) °C" }
        case .disk:
            upper = Band("Write", .transfer(.sonnet), hour, { $0.disk?.write }, transferRate)
            lower = Band("Read", .transfer(.orchid), hour, { $0.disk?.read }, transferRate)
        case .network:
            upper = Band("Upload", .transfer(.sol), hour, { $0.upload }, transferRate)
            lower = Band("Download", .transfer(.flash), hour, { $0.download }, transferRate)
        }
    }

    func fraction(_ value: Double, in band: Band) -> Double {
        switch band.style {
        case .load(let scale):
            return scale.barFraction(value, peak: band.high ?? 0)
        case .transfer:
            let peak = max(upper.high ?? 0, lower.high ?? 0)
            return peak > 0 ? value / peak : 0
        }
    }

    func rows(_ minute: MacHour.Minute?) -> [(String, String)] {
        [upper, lower].map { ($0.label, $0.amount(minute) ?? "Not measured") }
    }

    struct Layout {
        static let peakInset: CGFloat = 3
        let size: CGSize
        var step: CGFloat { size.width / CGFloat(MacHour.points) }
        var middle: CGFloat { size.height / 2 }
        var gap: CGFloat { size.height >= 80 ? 10 : 8 }
        var depth: CGFloat { max(0, middle - gap - Self.peakInset) }
        func x(_ i: Int) -> CGFloat { (CGFloat(i) + 0.5) * step }
        func point(at x: CGFloat) -> Int {
            guard step > 0 else { return 0 }
            return max(0, min(MacHour.points - 1, Int(x / step)))
        }
        func base(_ down: Bool) -> CGFloat { middle + (down ? gap : -gap) }
        func bar(_ i: Int, fraction: Double, down: Bool) -> CGRect {
            let height = depth * fraction
            return CGRect(x: x(i) - step * 0.35, y: base(down) - (down ? 0 : height), width: step * 0.7, height: height)
        }
    }

    func draw(_ layout: Layout, hour: MacHour, selected: Int?, in context: GraphicsContext) {
        let width = layout.size.width
        func tick(_ label: String, _ x: CGFloat, _ anchor: UnitPoint) {
            context.draw(Text(label).font(.system(size: 11)).monospacedDigit().foregroundStyle(secondaryInk),
                         at: CGPoint(x: x, y: layout.middle), anchor: anchor)
        }
        tick(clockTime(hour.time(0), seconds: false), 0, .leading)
        for i in width >= 200 ? [20, 40] : width >= 115 ? [30] : [] {
            tick(clockTime(hour.time(i), seconds: false), layout.x(i), .center)
        }
        tick("Now", width, .trailing)
        for down in [false, true] {
            let band = down ? lower : upper
            let base = layout.base(down)
            let edge = base + (down ? layout.depth : -layout.depth)
            context.fill([CGRect(x: 0, y: base - 0.35, width: width, height: 0.7)], line)
            func rect(_ index: Int) -> CGRect? {
                guard let value = band.values[index] else { return nil }
                return layout.bar(index, fraction: fraction(value, in: band), down: down)
            }
            switch band.style {
            case .load:
                var paths = [Color: Path]()
                for i in band.values.indices {
                    guard let bar = rect(i), bar.height > 0 else { continue }
                    paths[band.ink(band.values[i]), default: Path()].addRect(bar)
                }
                for (ink, path) in paths { context.fill(path, with: .color(ink)) }
                if let peak = band.peak, let bar = rect(peak), bar.height > 0 {
                    let y = down ? bar.maxY : bar.minY
                    context.fill(Path(ellipseIn: CGRect(x: layout.x(peak) - 2.3, y: y - 2.3, width: 4.6, height: 4.6)),
                                 with: .color(band.ink(band.high)))
                }
            case .transfer(let tone):
                context.fill(band.values.indices.compactMap(rect).filter { $0.height > 0 }, tone.color)
            }
            if let selected {
                let x = layout.x(selected)
                context.fill([CGRect(x: x - 0.35, y: min(base, edge), width: 0.7, height: layout.depth)], secondaryInk)
                if let bar = rect(selected), bar.height > 0 || kind == .power {
                    let y = down ? bar.maxY : bar.minY
                    let dot = Path(ellipseIn: CGRect(x: x - 3, y: y - 3, width: 6, height: 6))
                    context.fill(dot, with: .color(band.ink(band.values[selected])))
                    context.stroke(dot, with: .color(pane), lineWidth: 1)
                }
            }
        }
    }
}
