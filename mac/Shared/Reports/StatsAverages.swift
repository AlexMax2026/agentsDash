import Foundation

extension Stats {
    // Averages leave out responses that reported no usage or have no price.
    private func average(_ sum: Int?, over count: Int) -> Double? {
        guard let sum, count > 0 else { return nil }
        return Double(sum) / Double(count)
    }
    var tokensPerResponse: Double? { average(tokens, over: responses - missing) }
    var outputPerResponse: Double? { average(output, over: responses - missing) }
    var cost: Double? { estimate.map { $0.input + $0.output } }
    var costPerResponse: Double? {
        guard let cost, let estimate, estimate.priced > 0 else { return nil }
        return cost / Double(estimate.priced)
    }
    var cachedShare: Double? { average(cached, over: input ?? 0) }
    // The helper reports tokens per second.
    var outputPerMinute: Double? { speed.map { $0 * 60 } }
    var newInput: Int? { input.map { max(0, $0 - (cached ?? 0) - (written ?? 0)) } }
}
