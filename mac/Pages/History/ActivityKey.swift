import SwiftUI

// One color in the activity panel: an app, a model tier such as Opus, or a maker such as Claude.
struct SeriesKey: Hashable {
    let name: String
    let tone: SeriesTone
    let family: ModelFamily?

    init(_ name: String, tone: SeriesTone, family: ModelFamily?, byApp: Bool) {
        // The helper leaves the name empty for what the logs name no app or model for.
        self.name = byApp ? agentName(name).known : name.known
        self.tone = tone
        self.family = family
    }

    var label: SeriesLabel { family.map { SeriesLabel(text: name, logo: $0.logo) } ?? SeriesLabel(name, byApp: true) }
}

struct KeyItem: Identifiable {
    let key: SeriesKey
    // Ranks the entries that stay visible when the row runs out of width.
    let amount: Double
    let value: String
    var share = ""
    let detail: String
    var id: SeriesKey { key }
}

struct ActivityKey: View {
    let items: [KeyItem]
    var showValues = false
    var ringed = Set<SeriesKey>()
    @Binding var focus: SeriesKey?
    @State private var expanded = false

    var body: some View {
        let ranked = items.sorted { $0.amount > $1.amount }
        ViewThatFits(in: .horizontal) {
            ForEach(Array((0..<min(ranked.count, 8)).reversed()), id: \.self) { last in
                let shown = Set(ranked[...last].map(\.key))
                row(items.filter { shown.contains($0.key) }, extra: Array(ranked[(last + 1)...]))
            }
        }
    }

    private func row(_ shown: [KeyItem], extra: [KeyItem]) -> some View {
        HStack(spacing: 0) {
            ForEach(Array(shown.enumerated()), id: \.element.id) { i, item in
                let close = i > 0 && !showValues && item.key.family == shown[i - 1].key.family
                chip(item).padding(.leading, i == 0 ? 0 : close ? 12 : 20)
            }
            if !extra.isEmpty { more(extra).padding(.leading, 14) }
        }
    }

    private func chip(_ item: KeyItem) -> some View {
        let name = item.key.name
        return HStack(spacing: 5) {
            RoundedRectangle(cornerRadius: 3).fill(item.key.tone.color).frame(width: 11, height: 11)
                .overlay {
                    if ringed.contains(item.key) {
                        RoundedRectangle(cornerRadius: 3).inset(by: -2).stroke(primaryInk, lineWidth: 1.5)
                    }
                }
            Text(name.count > 24 ? name.prefix(12) + "…" + name.suffix(11) : name[...])
                .foregroundStyle(focus == nil || focus == item.key ? primaryInk : secondaryInk)
            if showValues {
                Text(item.value).foregroundStyle(primaryInk)
                if !item.share.isEmpty { Text(item.share).foregroundStyle(secondaryInk) }
            }
        }
        .font(.system(size: 12)).monospacedDigit().lineLimit(1).fixedSize().frame(height: 23)
        .contentShape(Rectangle())
        .onHover { inside in
            if inside { focus = item.key } else if focus == item.key { focus = nil }
        }
        .help(item.detail)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([name, item.value, item.share].filter { !$0.isEmpty }.joined(separator: ", "))
    }

    private func more(_ extra: [KeyItem]) -> some View {
        let entries = extra.map {
            LegendEntry(name: $0.key.name, label: $0.key.label, color: $0.key.tone.color,
                        value: [$0.value, $0.share].filter { !$0.isEmpty }.joined(separator: "  "),
                        amount: $0.amount, tone: $0.key.tone)
        }
        return Button {
            expanded.toggle()
        } label: {
            HStack(spacing: 4) {
                Text("+\(extra.count) more")
                Image(systemName: "chevron.down").font(.system(size: 11, weight: .medium))
            }.font(.system(size: 12)).foregroundStyle(aqua).contentShape(Rectangle())
        }
        .buttonStyle(.plain).fixedSize()
        .popover(isPresented: $expanded) { ChartLegend(entries: entries).overflow(entries) }
    }
}

struct IntensityBar: View {
    let shades: [Color]
    let level: Int?
    let top: String
    var unit = ""
    let help: String

    var body: some View {
        HStack(spacing: 6) {
            Text("0")
            HStack(spacing: 0) {
                ForEach(shades.indices, id: \.self) { i in
                    let left: CGFloat = i == 0 ? 3 : 0
                    let right: CGFloat = i == 6 ? 3 : 0
                    UnevenRoundedRectangle(
                        topLeadingRadius: left, bottomLeadingRadius: left,
                        bottomTrailingRadius: right, topTrailingRadius: right
                    ).fill(shades[i]).frame(width: 12, height: 10)
                        .overlay {
                            if i == level {
                                RoundedRectangle(cornerRadius: 3).inset(by: -1.5).stroke(primaryInk, lineWidth: 1.5)
                            }
                        }.zIndex(i == level ? 1 : 0)
                }
            }
            Text(top + "+" + (unit.isEmpty ? "" : " " + unit))
        }
        .font(.system(size: 11)).monospacedDigit().foregroundStyle(secondaryInk).fixedSize()
        .help(help)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(help + " From 0 to \(top) or more.")
    }
}

// Month names sit above the column that contains the first of the month.
struct CalendarAxis: View {
    // Weekday names and values share this column, left of every plot in the panel.
    nonisolated static let inset: CGFloat = 40
    nonisolated static let height: CGFloat = 20
    let columns: Int
    let labels: [(column: Int, text: String)]

    init(_ intervals: [Range<Int>], lead: Int = 0, rows: Int = 1) {
        let calendar = Calendar.current
        let columns = (intervals.count + lead + rows - 1) / rows
        self.columns = columns
        labels = intervals.indices.compactMap { i in
            let column = (i + lead) / rows
            let first = Date(ms: intervals[i].lowerBound)
            if columns < 13 { return i == 0 || (i + lead) % rows == 0 ? (column, shortDay(first)) : nil }
            let last = Date(ms: intervals[i].upperBound - 1)
            let day = calendar.component(.day, from: first)
            let month = calendar.component(.month, from: last)
            let opens = day == 1 || calendar.component(.month, from: first) != month
            let name = last.formatted(.dateTime.month(.abbreviated))
            guard columns > 54 else { return opens || i == 0 && (day < 19 || columns < 15) ? (column, name) : nil }
            guard opens, (month - 1).isMultiple(of: columns > 106 ? 6 : 3) else { return nil }
            return (column, month == 1 ? last.formatted(.dateTime.year()) : name)
        }
    }

    var body: some View {
        Canvas { context, size in
            let step = (size.width - Self.inset) / CGFloat(columns)
            var previous = -CGFloat.infinity
            for label in labels {
                let x = Self.inset + CGFloat(label.column) * step
                guard x - previous > 38, x + 30 <= size.width else { continue }
                context.draw(Text(label.text).font(.system(size: 11)).foregroundColor(secondaryInk),
                             at: CGPoint(x: x + 1, y: 7), anchor: .leading)
                previous = x
            }
        }.frame(height: Self.height).accessibilityHidden(true)
    }
}
