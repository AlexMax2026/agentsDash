import SwiftUI

// The leaders of one day of the calendar, as they are drawn.
struct HistoryGroups {
    struct Member: Hashable {
        let name: String
        let tone: SeriesTone
    }

    let members: [Member]
    let leadingAmount: Int?

    // One for each day, or nil for a day without a leader.
    static func list(_ chart: DayChart) -> [Self?] {
        var tones = [Int: SeriesTone]()
        for series in chart.series {
            for version in series.versions { tones[version[0]] = series.tone }
        }
        return zip(chart.leaders, chart.amounts).map { leaders, amount in
            leaders.isEmpty ? nil : Self(
                members: leaders.map { Member(name: chart.names[$0], tone: tones[$0] ?? .neutral) },
                leadingAmount: amount)
        }
    }

    var names: String { members.map { $0.name.known }.joined(separator: ", ") }

    func band(_ index: Int, in rect: CGRect) -> CGRect {
        let count = CGFloat(members.count)
        // Stack distinct models. Joint leaders share a mark side by side at the same height.
        if leadingAmount == nil {
            let h = rect.height / count
            return CGRect(x: rect.minX, y: rect.maxY - CGFloat(index + 1) * h, width: rect.width, height: h)
        }
        let w = rect.width / count
        return CGRect(x: rect.minX + CGFloat(index) * w, y: rect.minY, width: w, height: rect.height)
    }

    var familySummary: String {
        var families = [String]()
        var counts = [String: Int]()
        for member in members {
            let family = ModelFamily(model: member.name)?.rawValue ?? member.name
            if counts[family] == nil { families.append(family) }
            counts[family, default: 0] += 1
        }
        return families.map { "\($0) \(number(counts[$0]))" }.joined(separator: "  ·  ")
    }
}

// How many days one color leads, with the full names behind it, from the most days to the fewest.
struct SeriesTally {
    let key: SeriesKey
    let days: Int
    let ranked: [(name: String, days: Int)]

    init(_ series: DayChart.Series, names: [String], byApp: Bool) {
        key = SeriesKey(series.name, tone: series.tone, family: series.family, byApp: byApp)
        days = series.days
        ranked = series.versions.map { (name: names[$0[0]], days: $0[1]) }
    }

    func leads(_ name: String) -> Bool { ranked.contains { $0.name == name } }

    // Opus led 79 days · Opus 5.5 on 70 days, Opus 5 on 8
    func summary(_ verb: String) -> String {
        let total = "\(key.name) \(verb) \(countLabel(days, "day"))"
        guard key.family != nil else { return total }
        let names = ranked.prefix(3).enumerated().map { i, row in
            ModelFamily.shortName(row.name) + " on " + (i == 0 ? countLabel(row.days, "day") : number(row.days))
        }
        let rest = ranked.count - names.count
        return total + "  ·  " + (names + (rest > 0 ? ["\(rest) more"] : [])).joined(separator: ", ")
    }
}

struct RankList: View {
    @Environment(\.historyLayout) private var layout
    @ObservedObject var m: AppState
    let total: Stats
    let apps, models: [Breakdown]
    var compactMode = false
    private var order: BreakdownOrder {
        m.view.breakdownOrder ?? BreakdownOrder(BreakdownOrder.Column(rawValue: m.view.historyMetric) ?? .content)
    }
    private func header(_ column: BreakdownOrder.Column, _ title: String, width: CGFloat? = nil) -> some View {
        let selected = order.column == column
        let direction = order.ascending ? "ascending" : "descending"
        let next = order.selecting(column)
        return Button {
            m.view.breakdownOrder = next
        } label: {
            HStack(spacing: 4) {
                Text(title)
                Image(
                    systemName: selected ? (order.ascending ? "chevron.up" : "chevron.down") : "chevron.up.chevron.down"
                )
                .font(.system(size: 11, weight: .medium)).frame(width: 11)
            }.lineLimit(1).fixedSize()
                .frame(width: width, height: 34, alignment: .trailing)
                .frame(maxWidth: width == nil ? .infinity : width, alignment: .leading)
                .foregroundStyle(selected ? aqua : secondaryInk)
                .contentShape(Rectangle())
        }.buttonStyle(.plain)
            .accessibilityLabel(title)
            .accessibilityValue(selected ? "Sorted " + direction : "Not sorted")
            .help("Sort by " + title.lowercased() + (next.ascending ? " in ascending order" : " in descending order"))
    }
    private var sortedRows: [Breakdown] {
        let groups = m.view.historyGroup == "App" ? apps : models
        if compactMode {
            return groups.sorted {
                quantity($0.stats, m.view.hourlyKey) > quantity($1.stats, m.view.hourlyKey)
            }
        }
        if order.column == .models && m.view.historyGroup == "Model" {
            return groups.sorted {
                SeriesTone.inFamilyOrder(
                    (m.tone($0.name, byApp: false), $0.name), (m.tone($1.name, byApp: false), $1.name))
            }
        }
        return groups.sorted(by: order.precedes)
    }

    var body: some View {
        let rows = sortedRows
        VStack(spacing: 0) {
            HStack {
                Text(groupName(m.view.historyGroup) + (compactMode ? "s" : " breakdown")).font(.headline)
                Spacer()
                if compactMode {
                    Text("Select to filter").hintLabel()
                } else {
                    Text("Bars show " + (m.view.historyMetric == "Bytes" ? "logged bytes" : m.view.historyMetric.lowercased()))
                        .hintLabel()
                }
            }.bar(!compactMode && layout.height < 820 ? 39 : 44)
            Hairline()
            if !compactMode {
                HStack(spacing: 8) {
                    header(.name, groupName(m.view.historyGroup))
                    header(.content, "Content", width: 85)
                    header(.tokens, "Tokens", width: 82)
                    header(.active, "Active time", width: 94)
                    header(.sessions, "Sessions", width: 76)
                }.font(.system(size: 12, weight: .medium)).padding(.horizontal, 19).background(secondaryInk.opacity(0.04))
                Hairline()
            }
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(rows) { r in
                        Button {
                            if r.name.isEmpty { return }
                            m.edit { q in
                                if m.view.historyGroup == "App" {
                                    q.app = q.app == r.name ? "" : r.name
                                } else {
                                    q.model = q.model == r.name ? "" : r.name
                                }
                            }
                        } label: {
                            rankRow(r)
                        }.buttonStyle(.plain).modifier(HoverRow())
                    }
                    if rows.isEmpty { Blank(title: "No indexed events", reason: "Try another period or adjust the filters.") }
                }
            }.id(compactMode ? nil : m.view.breakdownOrder)
        }
    }
    func rankRow(_ row: Breakdown) -> some View {
        let byApp = m.view.historyGroup == "App"
        let color = m.tone(row.name, byApp: byApp).color
        let label = SeriesLabel(row.name, byApp: byApp)
        let s = row.stats
        let key = compactMode ? m.view.hourlyKey : m.view.historyMetric
        let frac = min(1, quantity(s, key) / max(1, quantity(total, key)))
        return HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 7) {
                HStack {
                    SeriesMark(label: label, color: color)
                    Text(label.text).lineLimit(1).fontWeight(.medium).help(agentName(row.name).known)
                    Spacer()
                    if compactMode { Text(formatted(s, key)) }
                }
                GeometryReader { g in
                    Capsule().fill(line).overlay(alignment: .leading) {
                        Capsule().fill(color).frame(width: g.size.width * frac)
                    }
                }.frame(height: 4)
            }
            if !compactMode {
                Text(shortBytes(s.bytes)).frame(width: 85, alignment: .trailing)
                Text(compact(s.tokens)).frame(width: 82, alignment: .trailing)
                Text(minutes(s.minutes)).frame(width: 94, alignment: .trailing)
                Text(number(s.threads)).frame(width: 76, alignment: .trailing)
            }
        }.monospacedDigit().padding(.horizontal, 19).frame(height: layout.rank).contentShape(Rectangle())
    }
}
