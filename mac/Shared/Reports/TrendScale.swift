import Foundation

// The plot stores interval totals. Log ticks are powers of ten in the displayed rate unit.
// Leave one interval below the lowest positive tick for zero, which has no logarithm.
struct TrendScale {
    let top: Double
    private let decades: Double

    init(top: Double, factor: Double = 1, minimum: Double? = nil) {
        if let minimum, minimum > 0 {
            let high = ceil(log10(top / factor))
            let low = floor(log10(minimum / factor))
            self.top = pow(10, high) * factor
            decades = 4 * max(1, ceil((high - low) / 3))
        } else {
            self.top = top
            decades = 0
        }
    }

    func fraction(_ value: Double) -> Double {
        guard value > 0 else { return 0 }
        if decades == 0 { return value / top }
        return max(0, 1 + log10(value / top) / decades)
    }

    func tick(_ index: Int) -> Double {
        guard index < 4 else { return 0 }
        let distance = Double(index) / 4
        return decades == 0 ? top * (1 - distance) : top * pow(10, -decades * distance)
    }

    static func dollars(_ amount: Double) -> String {
        if amount == 0 { return "$0" }
        if amount >= 1000 {
            return "$" + amount.formatted(.number.notation(.compactName).precision(.significantDigits(1...3)))
        }
        return String(format: "$%.3g", amount).replacingOccurrences(of: "e-0", with: "e-")
    }
}
