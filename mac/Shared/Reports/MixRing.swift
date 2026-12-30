import SwiftUI

struct MixPart {
    let name: String
    let value: Int
    let color: Color
    let help: String
}
// Empty groups are left out. Those under 1% share one row, which opens to list them.
struct MixGroups {
    static let fold = "Under 1%"
    let large: [MixPart], small: [MixPart]

    init(_ parts: [MixPart], whole: Double, folds: Bool) {
        // An empty mix still names its groups.
        let used = folds && parts.contains { $0.value > 0 } ? parts.filter { $0.value > 0 } : parts
        // Compare the share as shown, so a row that reads 1.0% never lands here.
        let tiny = used.filter { folds && $0.value > 0 && Double($0.value) / whole < 0.0095 }
        small = tiny.count > 1 ? tiny : []
        let hidden = Set(small.map(\.name))
        large = used.filter { !hidden.contains($0.name) }
    }
    var slices: [MixPart] {
        guard !small.isEmpty else { return large }
        let value = small.reduce(0) { $0 + $1.value }
        return large + [
            MixPart(
                name: Self.fold, value: value, color: ink(0x8F8D9C, 0x8B8D9A),
                help: small.map(\.name).joined(separator: ", "))
        ]
    }
}
struct MixRing<Header: View>: View {
    let parts: [MixPart]
    var folds = false
    let total: Int?
    let format: (Int?) -> String
    @Binding var selected: String?
    @ViewBuilder let header: Header
    @State private var hovered: String?
    @State private var open = false

    var body: some View {
        let whole = Double(max(1, total ?? 0))
        let groups = MixGroups(parts, whole: whole, folds: folds)
        let slices = groups.slices
        let focus = hovered ?? selected
        let part = (slices + groups.small).first { $0.name == focus }
        // A group inside the fold lights up the slice that holds it.
        let lit = part.map { part in slices.contains { $0.name == part.name } ? part.name : MixGroups.fold }
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 0) { header }.frame(height: 27)
            GeometryReader { geo in
                // A narrow ring gives way to the longest name in the list.
                let d = min(160, geo.size.height, geo.size.width * 0.42, max(96, geo.size.width - 155))
                let rows = slices + (open ? groups.small : [])
                HStack(spacing: 10) {
                    Button { selected = nil } label: {
                        ZStack {
                            ring(slices, whole: whole, lit: lit, diameter: d - 14).padding(7)
                            VStack(spacing: 3) {
                                Text(format(part?.value ?? total)).font(
                                    .system(size: d < 110 ? 14 : d < 130 ? 15 : 17, weight: .semibold)
                                ).monospacedDigit().foregroundStyle(primaryInk)
                                Text(part?.name ?? "Total").hintLabel()
                            }.lineLimit(1).minimumScaleFactor(0.92).frame(maxWidth: d - 38)
                        }.frame(width: d, height: d).contentShape(Circle())
                    }.buttonStyle(.plain).help(selected == nil ? "" : "Show total")
                    // Rows pad their highlight, so their text still ends at the panel's edge.
                    VStack(spacing: 0) {
                        ForEach(rows, id: \.name) { part in
                            row(part, whole: whole, quiet: groups.small.contains { $0.name == part.name })
                                .frame(height: min(25, geo.size.height / CGFloat(max(1, rows.count))))
                        }
                    }.frame(maxWidth: 219).padding(.trailing, -7)
                }.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private func ring(_ slices: [MixPart], whole: Double, lit: String?, diameter: CGFloat) -> some View {
        let shown = slices.indices.filter { slices[$0].value > 0 }
        // Two points between slices. The smallest ones stay visible.
        let gap = shown.count > 1 ? 2 / (Double.pi * diameter) : 0
        return ZStack {
            if shown.isEmpty { Circle().stroke(line, lineWidth: 14) }
            ForEach(shown, id: \.self) { i in
                let start = Double(slices.prefix(i).reduce(0) { $0 + $1.value }) / whole + gap / 2
                let end = start + max(0.002, Double(slices[i].value) / whole - gap)
                Circle().trim(from: start, to: end)
                    .stroke(lit == nil || lit == slices[i].name ? slices[i].color : line, lineWidth: 14)
                    .rotationEffect(.degrees(-90))
            }
        }
    }

    private func row(_ part: MixPart, whole: Double, quiet: Bool) -> some View {
        let fold = part.name == MixGroups.fold
        let active = selected == part.name
        return Button {
            if fold { open.toggle() } else { selected = active ? nil : part.name }
        } label: {
            HStack(spacing: 6) {
                if fold {
                    Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                        .rotationEffect(.degrees(open ? 90 : 0)).frame(width: 9)
                } else {
                    Circle().fill(part.color).frame(width: 9, height: 9)
                }
                Text(part.name).lineLimit(1)
                Spacer(minLength: 0)
                Text((Double(part.value) / whole).formatted(.percent.precision(.fractionLength(1))))
                    .monospacedDigit().fixedSize()
            }.font(.system(size: 12.5, weight: .medium)).foregroundStyle(fold || quiet ? secondaryInk : primaryInk)
                .padding(.horizontal, 7).frame(maxHeight: .infinity)
                .background {
                    if active || hovered == part.name {
                        RoundedRectangle(cornerRadius: 6).fill(secondaryInk.opacity(0.12))
                    }
                }
                .contentShape(Rectangle())
        }.buttonStyle(.plain).help(part.help)
            .onHover { inside in
                if inside { hovered = part.name } else if hovered == part.name { hovered = nil }
            }
            .accessibilityAddTraits(active ? .isSelected : [])
            .accessibilityValue(fold ? (open ? "Expanded" : "Collapsed") : "")
    }
}
// Two directions share a line, or stack where the title leaves too little room.
struct MixTotals: View {
    private struct Flow { let mark, value, help: String }
    private let flows: [Flow]

    init(sent: Int?, received: Int?) {
        flows = [
            Flow(mark: "↑", value: shortBytes(sent), help: "Sent to the model · \(number(sent)) bytes"),
            Flow(mark: "↓", value: shortBytes(received), help: "Received from the model · \(number(received)) bytes"),
        ]
    }
    init(input: Int?, output: Int?) {
        flows = [
            Flow(mark: "In", value: compact(input), help: "Input · \(number(input)) tokens"),
            Flow(mark: "Out", value: compact(output), help: "Output · \(number(output)) tokens"),
        ]
    }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) { items }.font(.system(size: 12, weight: .medium))
            VStack(alignment: .trailing, spacing: 0) { items }.font(.system(size: 11, weight: .medium))
        }
    }
    private var items: some View {
        ForEach(flows, id: \.mark) { flow in
            HStack(spacing: 4) {
                Text(flow.mark).foregroundStyle(secondaryInk)
                Text(flow.value).foregroundStyle(primaryInk).monospacedDigit()
            }.fixedSize().help(flow.help).accessibilityElement(children: .ignore).accessibilityLabel(flow.help)
        }
    }
}
// Logged bytes by what they contain, for a period, a turn or one response.
struct ContentMix<Title: View>: View {
    let bytes: [Int]
    let total, sent, received: Int?
    // A fixed height keeps the page still while the data changes. Otherwise short lists take less room.
    var listHeight: CGFloat?
    @ViewBuilder let title: Title
    @State private var selected: String?

    var body: some View {
        let parts = ContentClass.parts(bytes)
        let groups = MixGroups(parts, whole: Double(max(1, total ?? 0)), folds: true)
        let rows = CGFloat(groups.slices.count + groups.small.count)
        MixRing(
            parts: parts, folds: true, total: total, format: { shortBytes($0) }, selected: $selected
        ) {
            title
            Spacer(minLength: 8)
            MixTotals(sent: sent, received: received)
        }.frame(height: 39 + (listHeight ?? max(120, rows * 18)))
    }
}
extension ContentMix {
    init(_ stats: Stats, listHeight: CGFloat? = nil, @ViewBuilder title: () -> Title) {
        let known = stats.bytes != nil
        self.init(
            bytes: stats.mix, total: stats.bytes, sent: known ? stats.sent : nil, received: known ? stats.received : nil,
            listHeight: listHeight, title: title)
    }
}
extension ContentClass {
    // Largest first. Equal groups keep the order of the cases.
    static func parts(_ bytes: [Int]) -> [MixPart] {
        zip(allCases, bytes).enumerated()
            .sorted { ($1.element.1, $0.offset) < ($0.element.1, $1.offset) }
            .map { _, group in
                MixPart(
                    name: group.0.rawValue, value: group.1, color: group.0.color,
                    help: "\(group.0.detail). \(number(group.1)) logged bytes.")
            }
    }
    fileprivate var color: Color {
        switch self {
        case .prompt: aqua
        case .images: mauve
        case .files: peach
        case .search: sky
        case .git: gold
        case .commands: ink(0xF58BC0, 0xA3286F)
        case .tools: ink(0xA9D86B, 0x4C6B12)
        case .other: secondaryInk
        }
    }
    fileprivate var detail: String {
        switch self {
        case .prompt: "Your messages and the model's replies"
        case .images: "Images in messages and tool results"
        case .files: "Attached files, and files read or edited with tools or commands such as cat"
        case .search: "Output of commands and tools that search or list files, such as rg and ls"
        case .git: "Output of git and gh"
        case .commands: "Other shell commands, such as builds, tests and scripts"
        case .tools: "Other tools, such as web search, MCP and subagents"
        case .other: "Output without a matching tool call"
        }
    }
}
