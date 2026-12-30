import SwiftUI

struct PlanChangeDetail: View {
    let agent: LimitsReport.Agent
    let change: LimitsReport.Change
    let current: LimitsReport.Limit
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let details = change.details(agent.app, current: current)
        // The parts of the computers start at the change. A bar can start before it.
        let total = current.split?.reduce(into: LimitsReport.Amount(tokens: 0, usd: 0)) {
            $0.tokens += $1.tokens
            $0.usd += $1.usd
        } ?? agent.spent(change.at, current.end)
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                SessionIcon(app: agent.app, size: 20)
                Text(agentName(agent.app)).fontWeight(.semibold)
                Spacer()
                Text(usageMoment(change.at)).hintLabel()
            }
            Text(details.title).font(.system(size: 19, weight: .semibold))
            if let note = details.note { Note(text: note) }
            Hairline().padding(.vertical, 6)
            ForEach(details.rows.indices, id: \.self) { i in
                Pair(name: details.rows[i].name, value: details.rows[i].value)
            }
            Hairline().padding(.vertical, 6)
            Pair(name: "Used since change", value: samplePercent(current.consumed))
            Pair(name: "Tokens", value: tokenText(total.tokens))
            Pair(name: "At API prices", value: UsageUnit.value.text(total))
            if let sample = agent.trailing, let size = sample.size {
                let formula = tokenText(sample.tokens) + " ÷ " + samplePercent(sample.used)
                Pair(name: "Full 7d estimate", value: formula + " ≈ " + tokenText(size.tokens))
            }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }.padding(.top, 8)
        }.lineLimit(nil).font(.system(size: 13)).padding(18).frame(width: 336)
    }
}
