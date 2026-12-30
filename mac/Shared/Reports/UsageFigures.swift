import SwiftUI

// Totals for one range, shared by the Model page and the Overview card.
struct UsageTotal {
    let tokens, input, output, cached, sent, received, responses, unpriced: Int
    let usd: Double
    // Some message counts for several of the models that are added up.
    let joined: Bool
    var hit: Double? { input > 0 ? Double(cached) / Double(input) : nil }

    // `shared` tells what the rows of `models` have in common. A total of its own needs neither.
    init(_ rows: [Stats], models: [String], shared: [SharedUsage]) {
        let names = Set(models)
        var twice = [0, 0]
        var joined = false
        for row in shared {
            guard let times = SharedUsage.repeats(row.models, by: names.contains)[true] else { continue }
            twice = zip(twice, row.bytes).map { $0 + times * $1 }
            joined = joined || row.bytes.contains { $0 > 0 }
        }
        self.joined = joined
        func sum(_ value: (Stats) -> Int?) -> Int { rows.reduce(0) { $0 + (value($1) ?? 0) } }
        (tokens, input, output, cached) = (sum(\.tokens), sum(\.input), sum(\.output), sum(\.cached))
        (sent, received, responses) = (sum(\.sent) - twice[0], sum(\.received) - twice[1], sum(\.responses))
        unpriced = responses - sum { $0.estimate?.priced }
        usd = rows.reduce(0) { $0 + ($1.cost ?? 0) }
    }
}

struct UsageFigures: View {
    let total: UsageTotal
    let size: CGFloat
    // A second line splits each number.
    var detailed = false
    // Dollars that Claude Code counted and did not itemize. The total leaves them out.
    var unitemized: Double?

    var body: some View {
        let priced = total.usd > 0 || total.responses == 0
        HStack(alignment: .top, spacing: 0) {
            figure("Tokens", compact(total.tokens, digits: 3)) {
                pair(compact(total.input, digits: 3), compact(total.output, digits: 3))
            }.help("↑ \(number(total.input)) input tokens, cache included. ↓ \(number(total.output)) output tokens.")
            Hairline(vertical: true).padding(.horizontal, 4).padding(.vertical, 2)
            figure("Data", shortBytes(total.sent + total.received)) {
                pair(brief(total.sent), brief(total.received))
            }.help(
                "Logged content. ↑ \(brief(total.sent)) to the models, ↓ \(brief(total.received)) from the models."
                    + (total.joined ? " " + SharedUsage.note : ""))
            Hairline(vertical: true).padding(.horizontal, 4).padding(.vertical, 2)
            figure("Cache hit", total.hit.map { share($0) } ?? "—") {
                Meter(share: total.hit ?? 0, color: aqua).frame(width: 72, height: 14)
            }.help("Share of input tokens that the models read from their cache")
            Hairline(vertical: true).padding(.horizontal, 4).padding(.vertical, 2)
            figure("Cost", priced ? dollars(total.usd) : "—") {
                Text(compact(total.responses, digits: 3) + " requests")
            }.help(cost)
        }.fixedSize(horizontal: false, vertical: true)
    }

    private var cost: String {
        var text = "Estimated at public or custom API rates. Excludes subscription fees."
        if total.unpriced > 0 {
            text += " Left out: \(countLabel(total.unpriced, "response")) without a price or token details."
        }
        if let unitemized { text += " Not included: \(dollars(unitemized)) that Claude Code did not itemize." }
        return text
    }

    // Two amounts share a narrow line, so drop the decimals from 10 up.
    private func brief(_ bytes: Int) -> String { shortBytes(bytes).replacing(/(\d\d)\.\d+/) { $0.1 } }
    private func pair(_ up: String, _ down: String) -> some View { Text("↑ \(up) ↓ \(down)") }

    static func amount(_ value: String, size: CGFloat) -> some View {
        let unit = value.reversed().prefix { !$0.isNumber }.count
        let digits = value.count == unit ? value : String(value.dropLast(unit))
        let suffix = Text(value.count == unit ? "" : String(value.suffix(unit)))
            .font(.system(size: (size * 0.58).rounded(), weight: .medium)).foregroundStyle(secondaryInk)
        return Text("\(Text(digits))\(suffix)").font(.system(size: size, weight: .semibold)).monospacedDigit()
    }

    private func figure(_ name: String, _ value: String, @ViewBuilder detail: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(name).font(.system(size: 12, weight: .medium)).foregroundStyle(secondaryInk)
            Self.amount(value, size: size)
            if detailed { detail().font(.system(size: 11.5)).foregroundStyle(secondaryInk).monospacedDigit() }
        }.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
    }
}
