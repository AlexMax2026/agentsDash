import Foundation

/// The text a user edits before it becomes a set of rates in USD per million tokens.
struct PriceDraft: Equatable {
    var input = "", output = "", read = "", write = ""

    init(_ rates: TokenRates? = nil) {
        guard let rates else { return }
        input = Self.text(rates.input)
        output = Self.text(rates.output)
        read = rates.read.map(Self.text) ?? ""
        write = rates.write.map(Self.text) ?? ""
    }

    static func text(_ rate: Double) -> String { String(format: "%.6g", rate) }

    // Zero is a valid price, for example for a model that runs on this Mac.
    var rates: TokenRates? {
        func amount(_ text: String, blank: Double? = nil) -> Double? {
            let digits = text.trimmingCharacters(in: .whitespaces)
            if digits.isEmpty { return blank }
            guard let value = Double(digits.trimmingPrefix("$")), (0...1e6).contains(value) else { return nil }
            return value
        }
        // A blank cache price bills those tokens as regular input, as the form says.
        guard let input = amount(input), let output = amount(output),
            let read = amount(read, blank: input), let write = amount(write, blank: input) else { return nil }
        return TokenRates(input: input, output: output, read: read, write: write)
    }
}
