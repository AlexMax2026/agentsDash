import SwiftUI

// Sessions uses the same costs, columns, sorting and tooltips without a timeline or selection.
struct ModelTable: View {
    @ObservedObject var m: AppState
    let report: Report
    let models: [ModelUsage]
    let chosen: Set<String>
    let open: Bool
    let periods: UsagePeriods?
    let tip: HoverTip
    let width: CGFloat
    @Environment(\.dashboardHeight) private var height
    @State private var breakdown = 0
    @StateObject private var spot = MatrixSpot()
    @State private var sessionOrder = ModelOrder()

    private var session: Bool { periods == nil }
    private var order: ModelOrder { session ? sessionOrder : m.view.models.order }

    var body: some View {
        let term = session ? "" : m.query.search.trimmingCharacters(in: .whitespacesAndNewlines)
        let rows = order.sorted(term.isEmpty ? models : models.filter { $0.matches(term) })
        // A search looks for models, and this is none.
        let unitemized = !session && term.isEmpty ? report.unitemized : nil
        let matrix = CostMatrix(rows, unitemized: unitemized)
        let tokenScale = ModelBarScale.tokens(rows, unitemized: unitemized)
        let columns = ModelColumns(width: width, open: open, session: session, height: height, group: breakdown)
        VStack(spacing: 0) {
            if !session {
                HStack(spacing: 8) {
                    Text(countLabel(rows.count, "model")).font(.system(size: 13, weight: .semibold)).monospacedDigit()
                    PageSearch(m: m, prompt: "Search models").frame(width: 220)
                        .font(.system(size: 12.5, weight: .medium))
                    Spacer()
                }.padding(.horizontal, ModelColumns.margin).frame(height: 40)
                // A search narrows the totals too. Without one they include content that names no model.
                UsageFigures(
                    total: term.isEmpty
                        ? UsageTotal([report.total], models: [], shared: [])
                        : UsageTotal(rows.map(\.stats), models: rows.map(\.name), shared: report.shared ?? []),
                    size: columns.grouped ? 20 : 23,
                    detailed: true, unitemized: unitemized?.usd
                ).padding(.horizontal, ModelColumns.margin).padding(.top, height < 690 ? 8 : 13)
                    .padding(.bottom, height < 690 ? 8 : 12)
                Hairline()
            }
            VStack(spacing: 0) {
                head(columns)
                Hairline()
                if session {
                    ForEach(rows) { model in
                        values(line(model, matrix), matrix, columns, tokenScale)
                            .padding(.leading, ModelColumns.margin).frame(maxWidth: .infinity, alignment: .leading)
                            .modifier(HoverRow())
                    }
                } else {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(rows) { model in row(model, matrix, columns, tokenScale) }
                        }
                        if rows.isEmpty {
                            Blank(title: "No matching models", reason: "Try another period or adjust the filters.",
                                  icon: Page.model.icon)
                        }
                    }
                    .frame(maxHeight: rows.isEmpty ? .infinity : CGFloat(rows.count) * columns.rowHeight)
                }
                Hairline()
                HStack(spacing: 0) {
                    Text("% of cost").hintLabel().padding(.trailing, columns.gap)
                        .frame(width: columns.start, alignment: .trailing)
                    MatrixFoot(matrix: matrix, columns: columns)
                    Spacer(minLength: 0)
                }.frame(height: columns.footHeight).background(secondaryInk.opacity(0.04))
                // Below the shares, because none of them has it.
                if let unitemized { row(unitemized, matrix, columns, tokenScale) }
            }.background { MatrixShade(spot: spot, columns: columns) }
        }.frame(width: width).frame(maxHeight: .infinity, alignment: .top)
            .onChange(of: columns.indices) { _, _ in
                spot.move(to: nil)
                tip.hide()
            }
    }

    private func head(_ columns: ModelColumns) -> some View {
        HStack(spacing: 0) {
            if session {
                Color.clear.frame(width: ModelColumns.margin)
            } else {
                Button { m.view.models.picked = [] } label: {
                    Image(systemName: "minus.square.fill").font(.system(size: 15)).foregroundStyle(aqua)
                        .padding(.bottom, 8).frame(height: columns.head, alignment: .bottom)
                        .modifier(CheckColumn(gap: columns.gap))
                }.buttonStyle(.plain).help("Clear the selection").accessibilityLabel("Clear the selection")
                    .opacity(chosen.isEmpty ? 0 : 1).disabled(chosen.isEmpty).accessibilityHidden(chosen.isEmpty)
            }
            HStack(spacing: columns.gap) {
                VStack(alignment: .leading, spacing: 1) {
                    title(.model, columns.name, height: columns.stackDate ? 22 : columns.head,
                          stacked: columns.stackDate, help: "Sort by model family")
                    if columns.stackDate {
                        title(.firstSeen, columns.name, height: 22, stacked: true, help: "First record in your local logs")
                    }
                }
                if let seen = columns.seen {
                    title(.firstSeen, seen, height: columns.head,
                          help: "First record of the model in your local logs, in any range, agent or project")
                }
                if let bars = columns.bars, let periods {
                    VStack(alignment: .leading, spacing: 5) {
                        Text(periods.title).fontWeight(.medium).lineLimit(1).fixedSize()
                        PeriodAxis(periods: periods)
                    }.padding(.bottom, 7).frame(width: bars, height: columns.head, alignment: .bottomLeading)
                        .help("All rows share a square root scale. The busiest period in the table sets the maximum height.")
                }
                title(.tokens, ModelColumns.tokens, height: columns.head, help: "Sort by input plus output tokens")
                title(.cost, ModelColumns.cost, height: columns.head, help: costNote)
                title(.cached, ModelColumns.cached, height: columns.head, help: "Share of input tokens read from cache")
                MatrixHead(columns: columns, group: $breakdown)
            }
            Spacer(minLength: 0)
        }.font(.system(size: 12)).foregroundStyle(secondaryInk).frame(height: columns.head)
            .background(secondaryInk.opacity(0.04))
    }

    private func title(_ column: ModelOrder.Column, _ width: CGFloat, height: CGFloat, stacked: Bool = false, help: String) -> some View {
        let selected = order.column == column
        let leading = column == .model || column == .firstSeen
        return Button {
            if session { sessionOrder = order.selecting(column) }
            else { m.view.models.order = order.selecting(column) }
        } label: {
            Text(column.rawValue + (selected ? order.ascending ? " ↑" : " ↓" : "")).fontWeight(.medium)
                .foregroundStyle(selected ? aqua : secondaryInk).lineLimit(1).fixedSize().padding(.bottom, stacked ? 0 : 8)
                .frame(width: width, height: height, alignment: stacked ? .leading : leading ? .bottomLeading : .bottomTrailing)
                .contentShape(Rectangle())
        }.buttonStyle(.plain).help(help).accessibilityLabel(column.rawValue)
            .accessibilityValue(selected ? (order.ascending ? "Sorted ascending" : "Sorted descending") : "Not sorted")
    }

    private func row(_ model: ModelUsage, _ matrix: CostMatrix, _ columns: ModelColumns, _ tokenScale: ModelBarScale) -> some View {
        let on = chosen.contains(model.name), name = ModelFamily.shortName(model.name).known
        return HStack(spacing: 0) {
            Button { m.view.models.toggle(model.name, in: models) } label: {
                Image(systemName: on ? "checkmark.square.fill" : "square").font(.system(size: 15))
                    .foregroundStyle(on ? aqua : secondaryInk).frame(height: columns.rowHeight)
                    .modifier(CheckColumn(gap: columns.gap))
            }.buttonStyle(.plain).accessibilityLabel("Select " + name).accessibilityAddTraits(.isToggle)
                .accessibilityValue(on ? "On" : "Off")
            Button { m.view.models.show(model.name, in: models) } label: {
                values(line(model, matrix), matrix, columns, tokenScale).frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
        }.background(on ? aqua.opacity(0.10) : .clear).modifier(HoverRow())
    }

    private func row(_ usage: Unitemized, _ matrix: CostMatrix, _ columns: ModelColumns, _ tokenScale: ModelBarScale) -> some View {
        let on = m.view.models.showsUnitemized
        return Button { m.view.models.showsUnitemized.toggle() } label: {
            HStack(spacing: 0) {
                // It cannot be compared with a model, so it has no check box.
                Color.clear.frame(height: columns.rowHeight).modifier(CheckColumn(gap: columns.gap))
                values(line(usage, matrix), matrix, columns, tokenScale)
            }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
            .background(on ? aqua.opacity(0.10) : secondaryInk.opacity(0.055)).modifier(HoverRow(edge: .top))
    }

    private struct Line {
        let label: SeriesLabel
        let color: Color
        let help: String
        let seen: String?
        let seenHelp: String
        let bars: [Int?]
        let tokens: Int?
        let cost: Double?
        let costHelp: String
        let cached: Double?
        let cachedHelp: String
        let cells: [Double?]
    }

    private func line(_ model: ModelUsage, _ matrix: CostMatrix) -> Line {
        let stats = model.stats
        return Line(
            label: SeriesLabel(model.name, byApp: false), color: m.tone(model.name, byApp: false).color,
            help: model.name.known, seen: model.firstSeen.map(briefDay),
            seenHelp: model.firstSeen.map { "First local record: " + historyDate(Date(ms: $0)) }
                ?? "Available after the index upgrade",
            bars: model.bars, tokens: stats.tokens, cost: stats.cost,
            costHelp: priceCoverage(stats, unit: session ? "model call" : "response"),
            cached: stats.cachedShare,
            cachedHelp: "\(number(stats.cached)) of \(number(stats.input)) input tokens read from cache",
            cells: matrix.values[model.name]!)
    }

    private func line(_ usage: Unitemized, _ matrix: CostMatrix) -> Line {
        Line(
            label: .unitemized, color: secondaryInk,
            help: "Claude Code counted this in the totals of its runs and keeps no record of it. No other number on this page has it.",
            seen: briefDay(usage.since),
            seenHelp: "Claude Code tells the total of a run since " + historyDate(Date(ms: usage.since)),
            bars: usage.bars, tokens: usage.total, cost: usage.usd, costHelp: usage.costCoverage,
            cached: usage.cachedShare,
            cachedHelp: "\(number(usage.tokens.read)) of \(number(usage.total - usage.tokens.output)) input tokens read from cache",
            cells: matrix.unitemized)
    }

    private func values(_ line: Line, _ matrix: CostMatrix, _ columns: ModelColumns, _ tokenScale: ModelBarScale) -> some View {
        HStack(spacing: columns.gap) {
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 8) {
                    SeriesMark(label: line.label, color: line.color)
                    Text(line.label.text).font(.system(size: 13, weight: .semibold))
                }.help(line.help)
                if columns.stackDate {
                    Text(line.seen ?? "—").font(.system(size: 11.5)).foregroundStyle(secondaryInk)
                        .padding(.leading, 21).help(line.seenHelp)
                }
            }.frame(width: columns.name, alignment: .leading)
            if let seen = columns.seen {
                Text(line.seen ?? "—").foregroundStyle(line.seen == nil ? secondaryInk : primaryInk)
                    .frame(width: seen, alignment: .leading).help(line.seenHelp)
            }
            if let bars = columns.bars, let periods {
                PeriodBars(
                    periods: periods, values: line.bars, name: line.label.text, color: line.color, tip: tip, scale: tokenScale
                ).frame(width: bars, height: columns.plotHeight)
            }
            Text(compact(line.tokens, digits: 3)).fixedSize().frame(width: ModelColumns.tokens, alignment: .trailing)
                .help("\(number(line.tokens)) tokens")
            Text(dollars(line.cost)).foregroundStyle(line.cost == nil ? secondaryInk : primaryInk).fixedSize()
                .frame(width: ModelColumns.cost, alignment: .trailing).help(line.costHelp)
            Text(share(line.cached)).fixedSize().frame(width: ModelColumns.cached, alignment: .trailing)
                .help(line.cachedHelp)
            MatrixRow(
                name: line.label.text, values: line.cells, color: line.color, matrix: matrix, columns: columns,
                tip: tip, spot: spot)
        }.font(.system(size: 12.5)).monospacedDigit().lineLimit(1)
    }
}

// The check box fills the space from the edge of the table to the name, so it is easy to hit.
private struct CheckColumn: ViewModifier {
    let gap: CGFloat
    func body(content: Content) -> some View {
        content.frame(width: ModelColumns.check).padding(.leading, ModelColumns.margin).padding(.trailing, gap)
            .contentShape(Rectangle())
    }
}

let costNote = "Standard API rates in USD, or the prices you set. Estimates exclude subscriptions and discounts."

// The unit is the page's word for one answer of a model.
func priceCoverage(_ stats: Stats, unit: String) -> String {
    guard let priced = stats.estimate?.priced else { return "No price for this model. Select it on the Model page and choose Set price." }
    let open = stats.responses - priced
    return open > 0 ? "\(costNote) \(countLabel(open, unit)) without a price or token details." : costNote
}

// Compare individual periods across all rows in this view, including rows outside the scroll area.
struct ModelBarScale {
    let peak: Double

    static func tokens(_ models: [ModelUsage], unitemized: Unitemized? = nil) -> Self {
        let peak = models.reduce(unitemized?.bars.max() ?? 0) { peak, model in
            max(peak, model.bars.lazy.compactMap { $0 }.max() ?? 0)
        }
        return Self(peak: Double(peak))
    }

    func length(_ value: Double, in space: CGFloat, minimum: CGFloat) -> CGFloat {
        guard value > 0, peak > 0, space > 0 else { return 0 }
        return min(space, max(minimum, space * sqrt(value / peak)))
    }
}

struct PeriodBars: View {
    let periods: UsagePeriods
    let values: [Int?]
    let name: String
    let color: Color
    let tip: HoverTip
    let scale: ModelBarScale

    var body: some View {
        GeometryReader { geo in
            let slot = geo.size.width / CGFloat(max(1, values.count))
            let bar = slot - (slot < 3 ? 0.4 : slot < 8 ? 0.7 : 2)
            Canvas { context, size in
                for (i, value) in values.enumerated() {
                    let x = slot * CGFloat(i)
                    let height = scale.length(Double(value ?? 0), in: size.height, minimum: 1.5)
                    if height > 0 {
                        context.fill([CGRect(x: x, y: size.height - height, width: bar, height: height)], color)
                    } else {
                        context.fill([CGRect(x: x, y: size.height - 1, width: bar, height: 1)], line)
                    }
                }
            }.contentShape(Rectangle())
                .onContinuousHover(coordinateSpace: .named(HoverTip.space)) { phase in
                    guard case .active(let point) = phase else { return tip.hide() }
                    let x = point.x - geo.frame(in: .named(HoverTip.space)).minX
                    let i = min(values.count - 1, max(0, Int(x / slot)))
                    guard values.indices.contains(i), periods.bars.indices.contains(i) else { return tip.hide() }
                    tip.show(.init(periods.label(i), [(name, compact(values[i] ?? 0, digits: 3) + " tokens")]), at: point)
                }
        }.accessibilityElement(children: .ignore).accessibilityLabel(periods.title)
            .accessibilityValue(periods.peak(values).map { "Most: " + $0 } ?? "No usage")
    }
}

private struct PeriodAxis: View {
    let periods: UsagePeriods

    var body: some View {
        Canvas { context, size in
            for tick in periods.ticks(fitting: size.width) {
                context.draw(
                    Text(tick.text).font(.system(size: 11)).foregroundStyle(secondaryInk),
                    at: CGPoint(x: tick.position * size.width, y: 0), anchor: tick.position == 1 ? .topTrailing : .topLeading)
            }
        }.frame(height: 14).accessibilityHidden(true)
    }
}
