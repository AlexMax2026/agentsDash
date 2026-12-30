import SwiftUI

extension LimitChart {
    func values(at time: Int) -> HoverTip.Content {
        func left(_ limits: [LimitsReport.Limit]) -> String? {
            limits.last { $0.start <= time }?.used(at: time).map {
                let text = percentText(100 - $0)
                return (text.hasPrefix("<") ? "" : "about ") + text + " left"
            }
        }
        var rows = [HoverTip.Row(name: "7d limit", value: left(agent.main) ?? "Not reported", swatch: primaryInk)]
        if let short = left(agent.short) { rows.append(.init(name: "5h limit", value: short, swatch: shortLimit)) }
        for name in Set(agent.some.map(\.models)).sorted() {
            if let some = left(agent.some.filter { $0.models == name }) {
                rows.append(.init(name: name, value: some, swatch: someLimit))
            }
        }
        if let point = agent.trend.last(where: { $0.time <= time }) {
            let value = point.size.map { unit.text($0.amount) } ?? "—"
            rows.append(.init(name: "7d estimate", value: value, swatch: gold, valueColor: gold))
            if let change = point.size?.changeText(unit) {
                rows.append(.init(name: "Change vs 24h ago", value: change))
            }
            rows.append(.init(name: "Used in last 72h", value: samplePercent(point.used)))
        }
        if let limit = agent.main.last(where: { $0.start <= time }), time <= limit.end {
            rows.append(.init(name: "Plan", value: planName(limit.plan, app: agent.app)))
            if let origin = limit.origin { rows.append(.init(name: "Reported on", value: origin.name)) }
            if let asOf = limit.asOf { rows.append(.init(name: "Reported at", value: usageMoment(asOf))) }
            // Zooming in keeps the full report available for the running total.
            if limit.start >= report.start {
                let spent = agent.spent(limit.start, time)
                let changed = limit.current && agent.change != nil
                if changed, let used = limit.used(at: time) {
                    rows.append(.init(name: "Used since change", value: percentText(used - limit.baseline)))
                }
                rows.append(.init(name: changed ? "Tokens since change" : "Tokens in this 7d limit", value: tokenText(spent.tokens)))
                rows.append(.init(name: "At API prices", value: UsageUnit.value.text(spent)))
            }
        }
        return .init(usageMoment(time), rows: rows)
    }

    func values(from start: Int, until end: Int) -> HoverTip.Content {
        let spent = agent.spent(start, end)
        let title = usageMoment(start) + " to " + usageMoment(end)
        let main = agent.main
        let changes = main.filter { $0.endsAtChange && start < $0.end && $0.end < end }.map(\.end)
        if !changes.isEmpty {
            let edges = [start] + changes + [end]
            var rows: [HoverTip.Row] = []
            for (i, from) in edges.dropLast().enumerated() {
                let until = edges[i + 1]
                let plan = main.last { $0.start < until && $0.end > from }?.plan ?? ""
                let name = changes.count == 1 ? (i == 0 ? "Before" : "After") : usageMoment(from)
                let used = agent.drop(from, until).map { $0.formatted(.number.precision(.fractionLength(1))) + "% used" }
                rows.append(.init(name: name + " · " + planName(plan, app: agent.app),
                                  value: used ?? "Not reported", swatch: primaryInk))
            }
            rows.append(.init(name: "Tokens", value: tokenText(spent.tokens)))
            rows.append(.init(name: "At API prices", value: UsageUnit.value.text(spent)))
            return .init(title, rows: rows, note: "Each percentage uses its own allowance.")
        }
        let drop = agent.drop(start, end)
        let used = drop.map { "about " + $0.formatted(.number.precision(.fractionLength(1))) + "%" }
        let perPercent = drop.flatMap { $0 >= 1 ? tokenText(spent.tokens / $0) : nil }
        return .init(title, rows: [
            .init(name: "7d limit used", value: used ?? "Not reported", swatch: primaryInk),
            .init(name: "Tokens", value: tokenText(spent.tokens)),
            .init(name: "At API prices", value: UsageUnit.value.text(spent)),
            .init(name: "Tokens for 1%", value: perPercent ?? "—"),
        ])
    }
}
