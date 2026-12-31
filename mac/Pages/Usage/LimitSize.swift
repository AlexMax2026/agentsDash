import SwiftUI

// The rolling estimate can outlive a reset. The computer split belongs to this period.
struct LimitSize: View {
    nonisolated static let width: CGFloat = 216
    let agent: LimitsReport.Agent
    let unit: UsageUnit
    // List order, empty for local-only usage.
    let computers: [Computer]
    var noMatch: String?
    var compact = false

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 2 : 4) {
            let limit = agent.running
            if let limit, limit.plan != agent.plan || (agent.plan.isEmpty && agent.trailing == nil) {
                status("Plan unknown")
                Note(text: "Usage is saved. Estimates will resume once the plan is known.")
                    .lineLimit(nil)
            } else if let sample = agent.trailing, let size = sample.size {
                estimate(sample, size)
            } else if limit == nil, let last = agent.lastEstimate {
                estimateAmount(last.amount, atLeast: last.atLeast)
                Pair(name: "Last estimate", value: usageMoment(last.time))
            } else if let sample = agent.trailing, limit != nil || agent.left.contains(where: \.main) {
                calibration(sample)
            } else {
                Note(text: "Waiting for a current 7d reading.").lineLimit(nil)
            }
            if let split = limit?.split, !computers.isEmpty { byComputer(split) }
            if let sample = agent.trailing, let size = sample.size { basis(sample, size) }
            Spacer(minLength: 0)
        }.font(.system(size: 12)).lineLimit(1)
    }

    private func recentChange(_ sample: LimitsReport.Trailing) -> LimitsReport.Change? {
        guard let change = agent.change, change.before != change.after, change.at >= sample.start else { return nil }
        return change
    }

    @ViewBuilder
    private func estimateAmount(_ amount: LimitsReport.Amount, atLeast: String?) -> some View {
        let equivalent = unit.other.text(amount) + (unit == .value ? " tokens" : "")
        let primary = Text(Self.sign(atLeast) + unit.text(amount)).font(.system(size: compact ? 22 : 25, weight: .semibold))
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: 5) {
                primary
                if unit == .tokens { Text("tokens").foregroundStyle(secondaryInk) }
                Text("·  " + equivalent).foregroundStyle(secondaryInk)
            }
            VStack(alignment: .leading, spacing: 2) {
                primary
                Text(equivalent).foregroundStyle(secondaryInk)
            }
        }.font(.system(size: 13, weight: .medium)).monospacedDigit().padding(.bottom, 4)
        if let reason = atLeast {
            Text("At least. " + reason).foregroundStyle(gold).lineLimit(nil).fixedSize(horizontal: false, vertical: true)
        }
        Pair(name: "Per 1%", value: unit.text(amount.times(0.01)))
    }

    @ViewBuilder
    private func estimate(_ sample: LimitsReport.Trailing, _ size: LimitsReport.Size) -> some View {
        estimateAmount(size.amount, atLeast: sample.atLeast)
        if let some = agent.some.last(where: { $0.current && $0.plan == agent.plan && $0.size != nil }),
           let amount = some.size?.amount {
            Pair(name: some.models + " alone", value: Self.sign(some.atLeast) + unit.text(amount))
        }
        if let span = size.span { Pair(name: "Range", value: range(span)) }
        median
    }

    @ViewBuilder
    private func basis(_ sample: LimitsReport.Trailing, _ size: LimitsReport.Size) -> some View {
        let period = recentChange(sample).map { "Since " + usageMoment($0.at) } ?? "Last 72h"
        let readings = countLabel(size.readings, "reading") + (size.readings < 3 ? " · rough" : "")
        let spent = unit == .tokens ? tokenText(sample.tokens)
            : "$" + sample.usd.formatted(.number.precision(.fractionLength(2)))
        Hairline().padding(.top, 4).padding(.bottom, 3)
        HStack(spacing: 4) {
            Text(period).fontWeight(.medium)
            Spacer(minLength: 0)
            Text(readings).foregroundStyle(secondaryInk)
        }.font(.system(size: 11.5))
        HStack(spacing: 7) {
            Text(spent)
            Text("÷").foregroundStyle(secondaryInk)
            Text(samplePercent(sample.used))
            Text(sample.atLeast == nil ? "≈" : "≥").foregroundStyle(secondaryInk)
            Text(unit.text(size.amount)).fontWeight(.semibold)
        }.font(.system(size: 12.5)).monospacedDigit().minimumScaleFactor(0.9)
            .help("Recorded usage divided by the percentage of the limit used")
    }

    @ViewBuilder
    private func calibration(_ sample: LimitsReport.Trailing) -> some View {
        let needed = sample.needed
        if agent.change?.blocked == true || (agent.running?.used ?? 0) >= 100 {
            status("No quota left")
            Note(text: "Estimation starts after the next reset.").lineLimit(nil)
        } else if sample.used >= needed {
            status("Waiting for usage")
            Note(text: noMatch.map { $0 + "." } ?? Self.noTokens(computers)).lineLimit(nil)
        } else {
            status("Calibrating…")
            Pair(name: recentChange(sample) == nil ? "Used in last 3d" : "Used since change",
                 value: samplePercent(sample.used) + " / " + percentText(needed))
            ProgressView(value: sample.used, total: needed)
                .progressViewStyle(.linear).tint(aqua).padding(.vertical, 3)
                .accessibilityLabel("Usage needed for estimate")
            Pair(name: unit == .tokens ? "Tokens used" : "At API prices", value: unit.text(sample.amount))
            if let last = agent.lastEstimate {
                let amount = Self.sign(last.atLeast) + unit.text(last.amount)
                let time = usageMoment(last.time)
                ViewThatFits(in: .horizontal) {
                    Pair(name: "Last estimate", value: amount + " · " + time)
                    Pair(name: "Last estimate", value: amount + "\n" + time).lineLimit(2)
                }
            }
        }
        median
        if let previous = agent.previous, let size = previous.size, !previous.plan.isEmpty {
            Hairline().padding(.vertical, 5)
            Pair(name: previous.plan == agent.plan ? "Before adjustment" : "Previous plan",
                 value: planName(previous.plan, app: agent.app))
            Pair(name: "Past 7d estimate", value: Self.sign(previous.atLeast) + unit.text(size.amount))
        }
    }

    // A computer that nobody waits for can have used more of the limit.
    static func sign(_ atLeast: String?) -> String { atLeast == nil ? "≈ " : "≥ " }

    static func noTokens(_ computers: [Computer]) -> String {
        guard !computers.isEmpty else { return "No matching tokens." }
        let counted = computers.map(\.name).joined(separator: " or ")
        return "No matching tokens on \(counted)."
    }

    // Truncate names before numbers.
    private func byComputer(_ split: [LimitsReport.Share]) -> some View {
        let names = computers.map(\.name).joined(separator: " · ")
        return HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(names).foregroundStyle(secondaryInk).truncationMode(.tail).help(names)
            Spacer(minLength: 0)
            ComputerAmounts(computers: computers, split: split, unit: unit).fixedSize()
        }
    }

    @ViewBuilder
    private var median: some View {
        if let history = agent.historyMedian {
            let label = history.count > 1 ? "Median · \(history.count) periods" : "Last period"
            Pair(name: label, value: unit.text(history.amount))
        }
    }

    private func status(_ text: String) -> some View {
        Text(text).font(.system(size: 21, weight: .semibold)).padding(.top, 2).padding(.bottom, 4)
    }

    private func range(_ sizes: [LimitsReport.Amount]) -> String {
        let sorted = sizes.sorted { unit.amount($0) < unit.amount($1) }
        let (low, high) = (unit.text(sorted[0]), unit.text(sorted[sorted.count - 1]))
        return low == high ? low : low + " – " + high
    }
}

struct ComputerAmounts: View {
    let computers: [Computer]
    var compact = false
    let split: [LimitsReport.Share]
    let unit: UsageUnit

    var body: some View {
        HStack(spacing: 0) {
            ForEach(computers) { computer in
                if computer.id != computers.first?.id { Text(" · ") }
                if let share = split.first(where: { $0.computer == computer.id }) {
                    Text(unit.text(LimitsReport.Amount(tokens: share.tokens, usd: share.usd)))
                } else {
                    Text("—")
                }
            }
        }.monospacedDigit()
    }
}
