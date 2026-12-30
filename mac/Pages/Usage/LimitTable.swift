import SwiftUI

// Every weekly limit that is known, newest first.
struct LimitTable: View {
    let report: LimitsReport
    let unit: UsageUnit
    @Binding var all: Bool
    let width: CGFloat
    private static let row: CGFloat = 27

    // Earlier and unidentified plans remain available in the expanded table.
    private var rows: [LimitsReport.Past] {
        all ? report.past : report.past.filter { $0.current || $0.comparable }
    }
    private var folded: Int { report.past.count - rows.count }
    var height: CGFloat { CGFloat(rows.count + 1) * (Self.row + 1) + 52 }

    var body: some View {
        let rows = rows
        let top = rows.compactMap { $0.size.map { unit.amount($0.amount) } }.max() ?? 1
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                Text("7d limit history").font(.system(size: 14, weight: .semibold))
                Text(all ? "All plans" : "Current plans").hintLabel()
                Spacer()
                if all || folded > 0 {
                    Button(all ? "Current plans only" : "Show all plans (+\(folded))") { all.toggle() }
                        .buttonStyle(.plain).font(.system(size: 12, weight: .semibold)).foregroundStyle(aqua)
                }
            }.frame(height: 24).padding(.bottom, 4)
            line(["Agent", "Plan", "Period", "Used", "Tokens used", "Limit (tokens)", "Limit ($)"], heading: true) {
                Color.clear
            }
            ForEach(rows) { row in
                let previous = !row.current && !row.comparable, least = row.atLeast == nil ? "" : "≥ "
                Hairline()
                line([
                    agentName(row.app) + (report.account(of: row).map { " · " + $0 } ?? ""), planName(row.plan, app: row.app),
                    row.current ? usageMoment(row.start) + " – now" : shortDay(Date(ms: row.start)) + " – " + shortDay(Date(ms: row.end)),
                    percentText(row.used), tokenText(row.tokens), row.size.map { least + tokenText($0.tokens) } ?? "—",
                    row.size.map { least + dollars($0.usd) } ?? "—",
                ], app: row.app, previous: previous) {
                    GeometryReader { geo in
                        if let size = row.size, top > 0 {
                            UnevenRoundedRectangle(bottomTrailingRadius: 4, topTrailingRadius: 4).fill(previous ? mauve : aqua)
                                .frame(width: max(2, geo.size.width * unit.amount(size.amount) / top), height: 8)
                                .frame(maxHeight: .infinity)
                        }
                    }
                }.help(usageMoment(row.start) + " – " + (row.current ? "now" : usageMoment(row.end))
                        + (row.atLeast.map { "\nAt least. " + $0 } ?? ""))
            }
        }.padding(.horizontal, 19).padding(.top, 10).padding(.bottom, 14)
    }

    private func line(
        _ cells: [String], app: String? = nil, heading: Bool = false, previous: Bool = false,
        @ViewBuilder bar: () -> some View
    ) -> some View {
        let gap = min(18, max(12, width * 0.013))
        let fraction = max(0, width - 38 - 55 - 7 * gap) / 7.75
        let agent = max(178, fraction * 1.45)
        let period = max(130, fraction * 1.3)
        let column = max(0, width - 38 - 55 - agent - period - 7 * gap) / 5
        return HStack(spacing: gap) {
            HStack(spacing: 7) {
                if let app { SessionIcon(app: app, size: 16) }
                Text(cells[0]).help(cells[0])
            }.frame(width: agent, alignment: .leading)
            ForEach(1..<cells.count, id: \.self) { i in
                Text(cells[i]).fontWeight(i == (unit == .tokens ? 5 : 6) && !heading ? .semibold : nil).monospacedDigit()
                    .foregroundStyle(heading ? secondaryInk : previous && i == 1 ? mauve : primaryInk)
                    .frame(width: i == 2 ? period : i == 3 ? 55 : column,
                           alignment: i < 3 ? .leading : .trailing)
            }
            bar().frame(width: column)
        }.font(.system(size: heading ? 12 : 12.5, weight: heading ? .medium : .regular)).foregroundStyle(heading ? secondaryInk : primaryInk)
            .lineLimit(1).frame(height: Self.row).background(heading ? secondaryInk.opacity(0.04) : Color.clear)
            .accessibilityElement(children: .combine)
    }
}
