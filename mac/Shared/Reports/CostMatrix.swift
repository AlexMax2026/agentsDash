import SwiftUI

// What each model cost by agent, reasoning effort and token type. Every group adds up to the whole
// cost, except for efforts that have no column.
struct CostMatrix {
    struct Column { let name, title: String }

    // In the order of the dollars of a model's matrix.
    static let groups: [(name: String, columns: [Column])] = [
        ("Agent", [Column(name: "Main", title: "Main sessions"), Column(name: "Sub", title: "Subagents")]),
        ("Effort", [("low", "low"), ("med", "medium"), ("high", "high"), ("xhigh", "xhigh"), ("max", "max")].map {
            Column(name: $0, title: $1 + " effort")
        }),
        ("Token type", [
            Column(name: "Read", title: "Cache reads"), Column(name: "Write", title: "Cache writes"),
            Column(name: "Out", title: "Output"), Column(name: "New", title: "New input"),
        ]),
    ]
    static let columns = groups.flatMap(\.columns)

    // Dollars per column, by model.
    let values: [String: [Double]]
    let totals: [Double]
    let usd: Double
    // What is in none of the totals. A run has one total, so its agent and effort are unknown.
    let unitemized: [Double?]
    let scale: ModelBarScale

    // Of the models in the shown rows.
    init(_ models: [ModelUsage], unitemized: Unitemized? = nil) {
        let rows = models.map(\.matrix.columns)
        values = Dictionary(uniqueKeysWithValues: zip(models.map(\.name), rows))
        totals = Self.columns.indices.map { column in rows.reduce(0) { $0 + $1[column] } }
        // Main sessions and subagents share the whole cost.
        usd = totals[0] + totals[1]
        let types = unitemized.map { [$0.cost.read, $0.cost.write, $0.cost.output, $0.cost.new] } ?? []
        self.unitemized = Self.columns.dropLast(types.count).map { _ in nil } + types
        let peak = rows.reduce(types.max() ?? 0) { max($0, $1.max() ?? 0) }
        scale = ModelBarScale(peak: peak)
    }
}

// Keep the numeric columns sortable with a panel open. When the whole cost matrix
// no longer fits, the group selector changes the visible slice of the same values.
struct ModelColumns: Equatable {
    static let margin: CGFloat = 19, check: CGFloat = 16, cost: CGFloat = 56
    static let tokens: CGFloat = 50, cached: CGFloat = 52
    let gap, name, head, rowHeight, footHeight, plotHeight: CGFloat
    let seen, bars: CGFloat?
    let start, matrix, column: CGFloat
    let centers: [CGFloat]
    let indices: Range<Int>
    let session: Bool
    var grouped: Bool { indices.count < CostMatrix.columns.count }
    var stackDate: Bool { !session && seen == nil }

    private static let sessionRow: CGFloat = 36, sessionFoot: CGFloat = 32, sessionHead: CGFloat = 50
    static func sessionHeight(rows: Int) -> CGFloat {
        sessionHead + CGFloat(rows) * sessionRow + sessionFoot + 2 * 0.7
    }

    init(width: CGFloat, open: Bool, session: Bool = false, height: CGFloat = 710, group: Int = 0) {
        self.session = session
        let inner = width - 2 * Self.margin
        let space: CGFloat
        let groups = CostMatrix.groups
        let short = height < 690
        head = session ? Self.sessionHead : short ? 46 : 50
        rowHeight = session ? Self.sessionRow : min(56, max(35, height * 0.056))
        footHeight = session ? Self.sessionFoot : short ? 32 : 36
        plotHeight = min(32, max(20, height * 0.03))
        if session {
            let narrow = width < 830
            gap = narrow ? 7 : 14
            name = narrow ? 108 : 140
            space = narrow ? 8 : 23
            seen = nil
            bars = nil
        } else {
            let all = !open || inner >= 902
            func stretch(_ base: CGFloat, _ rate: CGFloat, _ limit: CGFloat) -> CGFloat {
                min(limit, base + max(0, inner - 902) * rate).rounded()
            }
            gap = inner < 755 ? 8 : stretch(12, 0.016, 28)
            name = stretch(118, 0.12, 185)
            seen = all ? 62 : nil
            bars = all ? stretch(84, 0.24, 280) : nil
            space = stretch(14, 0.04, 50)
        }
        let fixed = [session ? nil : Self.check, name, seen, bars, Self.tokens, Self.cost, Self.cached].compactMap { $0 }
        let before = fixed.reduce(0, +) + gap * CGFloat(fixed.count)
        start = Self.margin + before
        matrix = max(1, inner - before)
        if !session && inner < 755 {
            let first = groups.prefix(group).reduce(0) { $0 + $1.columns.count }
            let count = groups[group].columns.count
            indices = first..<(first + count)
            let step = matrix / CGFloat(count)
            column = step
            centers = (0..<count).map { step * (CGFloat($0) + 0.5) }
        } else {
            indices = CostMatrix.columns.indices
            column = max(1, (matrix - space * CGFloat(groups.count - 1)) / CGFloat(indices.count))
            var positions = [CGFloat]()
            for (i, group) in groups.enumerated() {
                for _ in group.columns {
                    positions.append(column * (CGFloat(positions.count) + 0.5) + space * CGFloat(i))
                }
            }
            centers = positions
        }
    }

    var barWidth: CGFloat { max(0, column - (session && column < 30 ? 6 : 8)) }
    var unknown: String {
        if grouped { return "Not reported" }
        return column >= 36 ? "Claude Code does not say which agent or effort" : "Agent and effort unknown"
    }
    func column(at x: CGFloat) -> Int? { centers.firstIndex { abs($0 - x) <= column / 2 } }
}

// The matrix column under the pointer. Rows change it without drawing the table again.
@MainActor
final class MatrixSpot: ObservableObject {
    @Published fileprivate(set) var column: Int?
    func move(to next: Int?) { if column != next { column = next } }
}

struct MatrixShade: View {
    @ObservedObject var spot: MatrixSpot
    let columns: ModelColumns

    var body: some View {
        if let column = spot.column, columns.centers.indices.contains(column) {
            RoundedRectangle(cornerRadius: 5).fill(secondaryInk.opacity(0.09)).frame(width: columns.column)
                .padding(.top, 22).padding(.bottom, 4)
                .offset(x: columns.start + columns.centers[column] - columns.column / 2)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        }
    }
}

struct MatrixHead: View {
    let columns: ModelColumns
    @Binding var group: Int

    var body: some View {
        Canvas { context, _ in
            var first = 0
            for group in CostMatrix.groups where !columns.grouped {
                let last = first + group.columns.count - 1
                context.draw(
                    Text(group.name).font(.system(size: 12, weight: .semibold)).foregroundStyle(primaryInk),
                    at: CGPoint(x: (columns.centers[first] + columns.centers[last]) / 2, y: 14))
                first = last + 1
            }
            for (column, x) in zip(CostMatrix.columns[columns.indices], columns.centers) {
                context.draw(
                    Text(column.name).font(.system(size: columns.column < 36 ? 11 : 11.5)).foregroundStyle(secondaryInk),
                    at: CGPoint(x: x, y: columns.head - (columns.grouped ? 10 : 15)))
            }
        }.accessibilityHidden(true)
            .frame(width: columns.matrix, height: columns.head)
            .overlay(alignment: .top) {
                if columns.grouped {
                    HStack(spacing: 1) {
                        ForEach(CostMatrix.groups.indices, id: \.self) { index in
                            Button {
                                group = index
                            } label: {
                                Text(CostMatrix.groups[index].name).lineLimit(1)
                                    .font(.system(size: 11.5, weight: .medium))
                                    .foregroundStyle(group == index ? primaryInk : secondaryInk)
                                    .padding(.horizontal, 6).frame(height: 21)
                                    .background(group == index ? highlight : .clear, in: RoundedRectangle(cornerRadius: 6))
                                    .contentShape(Rectangle())
                            }.buttonStyle(.plain).accessibilityAddTraits(group == index ? .isSelected : [])
                        }
                    }.padding(2).background(secondaryInk.opacity(0.10), in: RoundedRectangle(cornerRadius: 8))
                        .padding(.top, 2).accessibilityLabel("Cost breakdown")
                }
            }
            .help("Bar lengths use one square root scale for costs across the table.")
    }
}

// Each known cost gets its own track. Empty tracks distinguish zero from unknown.
struct MatrixRow: View {
    let name: String
    // Nil where the client does not tell.
    let values: [Double?]
    let color: Color
    let matrix: CostMatrix
    let columns: ModelColumns
    let tip: HoverTip
    let spot: MatrixSpot

    var body: some View {
        GeometryReader { geo in
            Canvas { context, size in
                for (x, value) in zip(columns.centers, values[columns.indices]) {
                    guard let value else { continue }
                    let width = columns.barWidth
                    var rect = CGRect(x: x - width / 2, y: size.height / 2 - 4, width: width, height: 8)
                    context.fill(Path(roundedRect: rect, cornerRadius: 2), with: .color(secondaryInk.opacity(0.12)))
                    rect.size.width = matrix.scale.length(value, in: width, minimum: 2)
                    if rect.width > 0 {
                        context.fill(Path(roundedRect: rect, cornerRadius: 2), with: .color(color))
                    }
                }
                let unknown = zip(columns.centers, values[columns.indices]).filter { $1 == nil }.map(\.0)
                if let first = unknown.first, let last = unknown.last {
                    context.draw(
                        Text(columns.unknown).font(.system(size: 11.5)).foregroundStyle(secondaryInk),
                        at: CGPoint(x: (first + last) / 2, y: size.height / 2))
                }
            }.contentShape(Rectangle())
                .onContinuousHover(coordinateSpace: .named(HoverTip.space)) { phase in
                    guard case .active(let point) = phase,
                        let column = columns.column(at: point.x - geo.frame(in: .named(HoverTip.space)).minX) else {
                        spot.move(to: nil)
                        return tip.hide()
                    }
                    spot.move(to: column)
                    tip.show(content(columns.indices.lowerBound + column), at: point)
                }
        }.frame(width: columns.matrix, height: columns.rowHeight)
            .accessibilityElement(children: .ignore).accessibilityLabel("Cost by agent, effort and token type")
            .accessibilityValue(
                zip(CostMatrix.columns, values).compactMap { column, value in
                    value.flatMap { $0 > 0 ? "\(column.title) \(dollars($0))" : nil }
                }.joined(separator: ", "))
    }

    private func content(_ column: Int) -> HoverTip.Content {
        let title = "\(name) · \(CostMatrix.columns[column].title)"
        guard let value = values[column] else {
            return .init(title, [], note: "Claude Code only gives a total for each run")
        }
        // The token types are always known and share the whole cost of the row.
        let own = values.suffix(CostMatrix.groups.last!.columns.count).reduce(0) { $0 + ($1 ?? 0) }
        let share = own > 0 ? portion(value / own) : "—"
        guard !values.contains(nil) else { return .init(title, [("Cost", dollars(value)), ("Of this", share)]) }
        return .init(title, [
            ("Cost", dollars(value)), ("Of \(name)", share),
            ("Of all", matrix.usd > 0 ? portion(value / matrix.usd) : "—"),
        ])
    }
}

// Each column's share of the whole cost.
struct MatrixFoot: View {
    let matrix: CostMatrix
    let columns: ModelColumns

    var body: some View {
        Canvas { context, size in
            guard matrix.usd > 0 else { return }
            for (x, total) in zip(columns.centers, matrix.totals[columns.indices]) {
                context.draw(
                    Text(portion(total / matrix.usd).replacingOccurrences(of: "%", with: ""))
                        .font(.system(size: 12, weight: .semibold)).monospacedDigit().foregroundStyle(primaryInk),
                    at: CGPoint(x: x, y: size.height / 2))
            }
        }.frame(width: columns.matrix, height: columns.footHeight)
            .accessibilityElement(children: .ignore).accessibilityLabel("Share of the cost")
            .accessibilityValue(
                matrix.usd > 0
                    ? zip(CostMatrix.columns, matrix.totals).map { "\($0.title) \(portion($1 / matrix.usd))" }
                        .joined(separator: ", ") : "Unknown")
    }
}
