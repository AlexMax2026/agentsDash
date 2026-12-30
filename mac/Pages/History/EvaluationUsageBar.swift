import SwiftUI

struct EvaluationUsageBar: View {
    let usage: EvaluationUsage
    var body: some View {
        let wirePartial = (usage.wireMissing ?? 0) > 0
        HStack(spacing: 14) {
            Tag(title: "Evaluations", color: mauve)
            Text(countLabel(usage.requests, "request"))
            Text("\(compact(usage.tokens))\(usage.missing > 0 ? "+" : "") tokens")
            if wirePartial && usage.wireMissing == usage.requests {
                Text("Traffic not recorded")
            } else {
                Text("\(shortBytes(usage.sent + usage.received))\(wirePartial ? "+" : "") traffic")
            }
            Text(usage.unpriced > 0 ? "Cost incomplete" : evalMoney(usage.cost))
            Spacer()
            Text("Total").hintLabel()
            // Zero with missing measurements means that nothing was measured, not that nothing was sent.
            if let bytes = usage.combinedWireBytes, bytes > 0 || !wirePartial {
                Text("\(shortBytes(bytes))\(wirePartial ? "+" : "") traffic")
                    .help("Gateway and evaluation traffic. A plus sign marks missing measurements. Logged content is excluded.")
            }
            Text("\(compact(usage.combinedTokens))\(usage.missing > 0 || usage.sessionMissing > 0 ? "+" : "") tokens")
                .fontWeight(.semibold)
                .help("\(number(usage.combinedTokens)) tokens in sessions and evaluations. A plus sign marks a partial count.")
        }.monospacedDigit().bar(38)
            .help(
                "A plus sign marks a partial count. Evaluations cover the tests started in this app. Total also includes sessions. Session rates exclude tests."
            )
    }
}
