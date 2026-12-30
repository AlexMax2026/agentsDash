import SwiftUI

// The main agent and the subagents keep these colors on the whole page.
let mainAgentTint = sky
let subagentTint = SeriesTone.olive.color
private let restTint = ink(0x697455, 0xACB390)

// What the models, the usage chart and the token mix describe for a session with subagents.
enum SessionPart: String, CaseIterable {
    case whole = "Whole session"
    case main = "Main agent"
    case subagents = "Subagents"
}

// Parts of a total in one small bar beside it.
struct SplitMark: View {
    let parts: [(color: Color, value: Double)]
    // Parts of a larger whole leave the rest of the bar empty.
    var whole: Double?

    var body: some View {
        let sum = max(0.000_001, whole ?? parts.reduce(0) { $0 + $1.value })
        GeometryReader { geo in
            HStack(spacing: 1) {
                ForEach(parts.indices, id: \.self) { i in
                    Rectangle().fill(parts[i].color).frame(width: geo.size.width * min(1, parts[i].value / sum))
                }
                Spacer(minLength: 0)
            }
        }.frame(width: 34, height: 5).background(line).clipShape(Capsule()).accessibilityHidden(true)
    }
}

// How much of a session came from its subagents. Each part opens on a click.
struct SessionSplit: View {
    let family: SessionGroup
    let row: SessionRow
    let open: (SessionRow) -> Void
    let showAll: () -> Void
    @State private var hovered: String?

    private struct Segment: Identifiable {
        let id: String
        let value: Double
        let color: Color
        let help: String
        let row: SessionRow?
    }

    // Subagents with a segment of their own. The rest share one.
    static let largest = 12
    private var subagent: Bool { row.id != family.root.id }
    private var total: Double { Double(max(1, family.tokens)) }

    var body: some View {
        let root = family.root
        let list = segments
        VStack(spacing: 12) {
            part("Main agent", root.tokens, Array(list.prefix(1)),
                 activity(root.stats.cost, root.stats.responses, root.stats.minutes))
            if subagent {
                let rank = family.rank(row).map { " · #\($0) of \(family.subagents.count)" } ?? ""
                let own = Segment(id: row.id, value: Double(row.tokens),
                                  color: subagentTint, help: row.subagentTitle, row: row)
                part("This subagent" + rank, row.tokens, [own], activity(row.stats.cost, row.stats.responses, row.stats.minutes))
            } else {
                part(countLabel(family.subagents.count, "subagent"), family.subagentTokens, Array(list.dropFirst()),
                     activity(family.subagentCost, family.responses - root.stats.responses, family.subagentMinutes))
            }
        }.padding(.horizontal, 19).padding(.vertical, 12).background(secondaryInk.opacity(0.055))
    }

    private var segments: [Segment] {
        let root = family.root
        let big = family.subagents.prefix(Self.largest).prefix(while: { Double($0.tokens) / total >= 0.012 })
        let rest = family.subagents.dropFirst(big.count)
        let restTokens = Double(rest.reduce(0) { $0 + $1.tokens })
        var list = [
            Segment(
                id: root.id, value: Double(root.tokens), color: mainAgentTint,
                help: "Main agent · \(compact(root.tokens)) · \(share(Double(root.tokens) / total)) · \(dollars(root.stats.cost))",
                row: root)
        ]
        list += big.map { sub in
            Segment(
                id: sub.id, value: Double(sub.tokens), color: subagentTint,
                help: "\(sub.subagentTitle) · \(compact(sub.tokens)) · \(share(Double(sub.tokens) / total)) · \(dollars(sub.stats.cost))",
                row: sub)
        }
        if !rest.isEmpty {
            list.append(Segment(
                id: "rest", value: restTokens, color: restTint,
                help: "\(countLabel(rest.count, "smaller subagent")) · \(compact(Int(restTokens))) · \(share(restTokens / total))",
                row: nil))
        }
        return list
    }

    private func activity(_ cost: Double?, _ calls: Int, _ time: Int) -> String {
        "\(dollars(cost)) · \(countLabel(calls, "model call")) · \(minutes(time))"
    }

    private func part(_ name: String, _ tokens: Int, _ bars: [Segment], _ hint: String) -> some View {
        let fraction = Double(tokens) / total
        return HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 7) {
                    Circle().fill(bars.first?.color ?? subagentTint).frame(width: 8, height: 8)
                    Text(name).fontWeight(.semibold)
                }
                Text(hint).font(.system(size: 11.5)).foregroundStyle(secondaryInk).help(hint)
            }.frame(width: 236, alignment: .leading)
            GeometryReader { geo in
                let width = geo.size.width * fraction
                let gap = min(1, width / CGFloat(max(1, bars.count * 2)))
                let available = max(0, width - gap * CGFloat(max(0, bars.count - 1)))
                HStack(spacing: gap) {
                    ForEach(bars) { segment in
                        button(segment).frame(width: available * segment.value / Double(max(1, tokens)))
                    }
                }.clipShape(RoundedRectangle(cornerRadius: 4))
            }.frame(height: 12).background(line, in: RoundedRectangle(cornerRadius: 4))
            Text(compact(tokens)).fontWeight(.semibold).frame(width: 68, alignment: .trailing)
            Text(share(fraction)).foregroundStyle(secondaryInk).frame(width: 50, alignment: .trailing)
        }.font(.system(size: 12.5)).monospacedDigit().lineLimit(1)
    }

    private func button(_ segment: Segment) -> some View {
        Button {
            if let target = segment.row { open(target) } else { showAll() }
        } label: {
            Rectangle().fill(segment.color)
                .overlay { if hovered == segment.id { Rectangle().strokeBorder(primaryInk, lineWidth: 2) } }
                .contentShape(Rectangle())
        }.buttonStyle(.plain).help(segment.help).accessibilityLabel(segment.help)
            .onHover { inside in
                if inside { hovered = segment.id } else if hovered == segment.id { hovered = nil }
            }
    }
}

// The subagents of a session on its own time axis. A row opens its subagent.
struct SubagentTable: View {
    let family: SessionGroup
    @Binding var all: Bool
    let open: (SessionRow) -> Void
    @Environment(\.sessionLayout) private var layout
    @State private var order = "Tokens"

    var body: some View {
        let sorted = order == "Tokens" ? family.subagents
            : family.subagents.sorted { ($0.stats.first ?? 0) < ($1.stats.first ?? 0) }
        let shown = all ? sorted : Array(sorted.prefix(SessionSplit.largest))
        let lanes = layout.detail >= 820
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Caption(name: "Subagents", icon: "point.3.connected.trianglepath.dotted")
                Text("\(countLabel(family.subagents.count, "subagent")) · \(compact(family.subagentTokens)) · \(dollars(family.subagentCost))")
                    .hintLabel().monospacedDigit().lineLimit(1)
                Spacer(minLength: 0)
                Segments(items: ["Tokens", "Started"], value: $order).help("Order by tokens or by start")
            }.bar(44)
            Hairline()
            columns {
                Text("Subagent").frame(minWidth: 150, maxWidth: .infinity, alignment: .leading)
                if lanes { axis.frame(maxWidth: .infinity) }
            } tokens: { Text("Tokens") } hit: { Text("Token hit rate") } share: { Text("Share of session") } cost: { Text("Cost") }
                .font(.system(size: 12)).foregroundStyle(secondaryInk).frame(height: 30).overlay(alignment: .bottom) { Hairline() }
            ForEach(shown) { row in
                Button { open(row) } label: { line(row, lanes: lanes).contentShape(Rectangle()) }
                    .buttonStyle(.plain).modifier(HoverRow()).help(row.subagentTitle + " · open this subagent")
            }
            if family.subagents.count > SessionSplit.largest {
                HStack(spacing: 12) {
                    if !all {
                        let rest = sorted.dropFirst(SessionSplit.largest)
                        Text(countLabel(rest.count, "more subagent") + " · " + compact(rest.reduce(0) { $0 + $1.tokens }))
                            .hintLabel().monospacedDigit()
                    }
                    Spacer(minLength: 0)
                    Button(all ? "Show the \(SessionSplit.largest) largest" : "Show all \(family.subagents.count)") {
                        all.toggle()
                    }.buttonStyle(.plain).foregroundStyle(aqua).font(.system(size: 12.5))
                }.padding(.horizontal, 19).frame(height: 38)
            }
        }
    }

    private var span: (first: Int, length: Double) {
        let first = family.first ?? 0
        return (first, Double(max(1, (family.last ?? first) - first)))
    }

    private var axis: some View {
        HStack(spacing: 0) {
            Text(clockTime(span.first, seconds: false))
            Spacer(minLength: 4)
            Text(clockTime(span.first + Int(span.length / 2), seconds: false))
            Spacer(minLength: 4)
            Text(clockTime(span.first + Int(span.length), seconds: false))
        }.font(.system(size: 11)).monospacedDigit()
    }

    private func columns<Name: View, Tokens: View, Hit: View, Share: View, Cost: View>(
        @ViewBuilder name: () -> Name, @ViewBuilder tokens: () -> Tokens,
        @ViewBuilder hit: () -> Hit, @ViewBuilder share: () -> Share, @ViewBuilder cost: () -> Cost
    ) -> some View {
        HStack(spacing: 12) {
            name()
            tokens().frame(width: 64, alignment: .trailing)
            hit().frame(width: 92, alignment: .trailing)
            share().frame(width: 110, alignment: .trailing)
            cost().frame(width: 58, alignment: .trailing)
        }.padding(.horizontal, 19).lineLimit(1)
    }

    private func line(_ row: SessionRow, lanes: Bool) -> some View {
        let largest = Double(max(1, family.subagents.first?.tokens ?? 1))
        return columns {
            VStack(alignment: .leading, spacing: 3) {
                Text(row.subagentTitle).fontWeight(.medium)
                Text("\(ModelFamily.shortName(row.model).known) · \(clockTime(row.stats.first, seconds: false)) – \(clockTime(row.stats.last, seconds: false))")
                    .hintLabel().help("\(row.shortID) · \(countLabel(row.stats.responses, "model call"))")
            }.frame(minWidth: 150, maxWidth: .infinity, alignment: .leading)
            if lanes { lane(row).frame(maxWidth: .infinity) }
        } tokens: {
            Text(compact(row.tokens)).fontWeight(.medium)
        } hit: {
            Text(share(row.stats.cachedShare))
        } share: {
            HStack(spacing: 8) {
                SessionBar(value: Double(row.tokens) / largest, color: subagentTint)
                Text(share(family.fraction(row))).frame(width: 42, alignment: .trailing)
            }
        } cost: {
            Text(dollars(row.stats.cost))
        }.font(.system(size: 12.5)).monospacedDigit().frame(height: 44)
    }

    private func lane(_ row: SessionRow) -> some View {
        let (first, length) = span
        let start = Double((row.stats.first ?? first) - first) / length
        let end = Double((row.stats.last ?? first) - first) / length
        return GeometryReader { geo in
            ZStack(alignment: .leading) {
                RoundedRectangle(cornerRadius: 3).fill(secondaryInk.opacity(0.07))
                RoundedRectangle(cornerRadius: 3).fill(subagentTint)
                    .frame(width: max(2, geo.size.width * max(0.006, end - start)))
                    .offset(x: geo.size.width * start)
            }
        }.frame(height: 12).help("Worked \(clockTime(row.stats.first, seconds: false)) – \(clockTime(row.stats.last, seconds: false))")
    }
}

// A share of the longest bar in a column.
struct SessionBar: View {
    let value: Double
    let color: Color

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(line)
                Capsule().fill(color).frame(width: geo.size.width * min(1, max(0, value)))
            }
        }.frame(height: 6).accessibilityHidden(true)
    }
}

extension Stats {
    // These numbers without a part of them. Times, speeds and counts of distinct things keep the whole.
    func without(_ part: Stats) -> Stats {
        func less(_ a: Int?, _ b: Int?) -> Int? { a.map { max(0, $0 - (b ?? 0)) } }
        let cost = estimate.map { whole in
            UsageEstimate(
                input: max(0, whole.input - (part.estimate?.input ?? 0)),
                output: max(0, whole.output - (part.estimate?.output ?? 0)),
                priced: max(0, whole.priced - (part.estimate?.priced ?? 0)))
        }
        return Stats(
            events: max(0, events - part.events), threads: max(0, threads - part.threads), models: models,
            minutes: max(0, minutes - part.minutes), sent: max(0, sent - part.sent),
            received: max(0, received - part.received), responses: max(0, responses - part.responses),
            missing: max(0, missing - part.missing), tools: max(0, tools - part.tools),
            mix: mix.indices.map { max(0, mix[$0] - (part.mix.indices.contains($0) ? part.mix[$0] : 0)) },
            bytes: less(bytes, part.bytes), input: less(input, part.input), output: less(output, part.output),
            cached: less(cached, part.cached), written: less(written, part.written), tokens: less(tokens, part.tokens),
            first: first, last: last, ttft: ttft, speed: speed, unfinished: max(0, unfinished - part.unfinished),
            estimate: cost)
    }
}
