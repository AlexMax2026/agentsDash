import Foundation

extension LimitsReport {
    // Only an agent with several accounts has to say which one a limit belongs to.
    func account(of row: Past) -> String? {
        let keys = Set(past.filter { $0.app == row.app }.map(\.key) + agents.filter { $0.app == row.app }.map(\.key))
        return keys.count > 1 ? accountName(row.account) : nil
    }
}

// Tokens, or what they would cost at API prices.
enum UsageUnit: String, CaseIterable {
    case tokens = "Tokens", value = "API value"

    func amount(_ a: LimitsReport.Amount) -> Double { self == .tokens ? a.tokens : a.usd }
    func text(_ a: LimitsReport.Amount) -> String { self == .tokens ? tokenText(a.tokens) : a.usd > 0 ? dollars(a.usd) : "$0" }
    // Where the room is short, such as beside an axis. Like `text`, it stops at a tenth of a cent.
    func brief(_ amount: Double) -> String {
        let text = compact(Int(amount.rounded()), digits: 2)
        if self == .tokens { return text }
        return amount >= 1000 ? "$" + text : amount > 0 && amount < 0.1 ? dollars(amount) : TrendScale.dollars(amount)
    }
    var other: UsageUnit { self == .tokens ? .value : .tokens }
}

func tokenText(_ value: Double) -> String { compact(Int(value.rounded()), digits: 3) }
func percentText(_ value: Double) -> String { value > 0 && value < 1 ? "<1%" : "\(Int(value.rounded()))%" }
// Keep 9.9% distinct from the 10% required for a sample.
func samplePercent(_ value: Double) -> String { value.formatted(.number.precision(.fractionLength(0...1))) + "%" }

// Logs name an account only by a number.
func accountName(_ account: String) -> String { account.isEmpty ? "Unknown account" : account }

func usageMoment(_ time: Int) -> String { weekday(time) + " " + clockTime(time, seconds: false) }

extension LimitsReport.Change {
    var resetRule: String { fresh ? "New 7d period" : "Same reset" }
    var label: String { action + " · " + resetRule }

    func transition(_ app: String) -> String {
        before == after ? action : planName(before, app: app) + " → " + planName(after, app: app)
    }

    func details(_ app: String, current: LimitsReport.Limit) -> HoverTip.Content {
        let note: String
        if after.isEmpty {
            note = "The plan could not be identified. Earlier estimates stay in history."
        } else if blocked {
            note = "The new allowance was already used up when the plan changed."
        } else if fresh {
            note = "A new 7d period started with the plan change."
        } else {
            note = "The balance adjustment is excluded from usage."
        }
        return .init(transition(app), [
            ("Before change", percentText(100 - previous) + " left"),
            ("After change", percentText(100 - baseline) + " left"),
            ("Now", percentText(100 - current.used) + " left"),
            (resetRule, usageMoment(current.resets)),
        ], note: note)
    }
}
