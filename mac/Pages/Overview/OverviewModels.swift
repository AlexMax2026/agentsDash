import SwiftUI

struct OverviewModels: View {
    @ObservedObject var m: AppState
    let usage: OverviewReport.Usage
    let tip: HoverTip
    let width, margin: CGFloat

    private var range: OverviewReport.Range? {
        guard let index = HistoryRange.recent.firstIndex(of: m.view.overview.range) else { return nil }
        return usage.ranges.indices.contains(index) ? usage.ranges[index] : nil
    }

    var body: some View {
        let inner = max(8, 2 * margin - 19)
        let room = max(0, width - 19 - inner)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                PageLink(title: "Models", page: .model) { m.openModels() }
                HStack(spacing: 4) {
                    if !m.choosesComputer || room >= 565 { Text("Square root scale") }
                    Image(systemName: "info.circle")
                }.font(.system(size: 11.5)).foregroundStyle(secondaryInk)
                    .accessibilityElement(children: .ignore).accessibilityLabel("Square root scale")
                    .tip(tip) {
                        .init("Tokens by model", [], note: "Widths use the square root of each token count, with a minimum width for small values. Percentages show actual shares.")
                    }
                if m.choosesComputer { ComputerPicker(m: m) }
                Spacer(minLength: 0)
                Segments(
                    items: HistoryRange.recent.map(\.rawValue),
                    value: Binding(
                        get: { m.view.overview.range.rawValue },
                        set: { m.view.overview.range = .init(rawValue: $0) ?? .week }))
                    .help(m.view.overview.range.title)
            }.frame(height: 27)
            if let range {
                Spacer(minLength: 0)
                ModelFigures(range: range, hourly: m.view.overview.range == .day, tip: tip, width: room)
                Spacer(minLength: 0)
                OverviewTokenBar(tiers: range.tiers, tip: tip, width: room) { m.openModels($0) }
                    .id(m.view.overview.range)
                Spacer(minLength: 0)
            }
        }.frame(width: room).padding(.leading, 19).padding(.trailing, inner)
            .frame(width: width, alignment: .leading)
    }
}

private struct ModelFigures: View {
    let range: OverviewReport.Range
    let hourly: Bool
    let tip: HoverTip
    let width: CGFloat
    private var narrow: Bool { width < 510 }
    private var height: CGFloat { narrow ? 42 : 46 }

    var body: some View {
        let total = UsageTotal(range.total)
        let gap: CGFloat = narrow ? 12 : width * (width >= 760 ? 0.06 : 0.04)
        let cacheWidth: CGFloat = narrow ? 124 : 140
        // Data needs extra room for the decimal and the byte unit.
        let column = (width - 2 * gap - cacheWidth) / 2.12
        HStack(alignment: .top, spacing: gap) {
            figure("Tokens", compact(total.tokens, digits: 3)) {
                trend(range.trends.tokens, mauve)
            }.frame(width: column)
                .tip(tip) {
                    .init("Tokens", [("Input including cache", number(total.input)), ("Output", number(total.output))],
                        note: peak(range.trends.tokens) { number($0) })
                }
            figure("Data", shortBytes(total.sent + total.received)) {
                trend(range.trends.data, sky)
            }.frame(width: column * 1.12)
                .tip(tip) {
                    .init("Logged data", [("Sent to models", shortBytes(total.sent)), ("Received", shortBytes(total.received))],
                        note: peak(range.trends.data) { shortBytes($0) })
                }
            figure("Cache hit", share(total.hit)) {
                if let hit = total.hit { cacheRing(hit) }
            }.frame(width: cacheWidth)
                .tip(tip) {
                    .init("Cache hit", [("Cache read", number(total.cached) + " tokens"), ("Input", number(total.input) + " tokens")],
                        note: "Share of input tokens read from cache.")
                }
        }
    }

    private func peak(_ values: [Int], format: (Int) -> String) -> String? {
        guard let peak = values.max(), peak > 0 else { return nil }
        return "Each bar shows one \(hourly ? "hour" : "day"). Peak \(format(peak))."
    }

    @ViewBuilder private func trend(_ values: [Int], _ color: Color) -> some View {
        if values.contains(where: { $0 > 0 }) {
            Spark(values: values.map(Double.init), color: color, positions: [], bars: true).frame(maxWidth: 104)
        }
    }

    private func cacheRing(_ hit: Double) -> some View {
        let stroke = height * 0.14
        return ZStack {
            Circle().trim(from: hit, to: 1).stroke(danger, lineWidth: stroke)
            Circle().trim(from: 0, to: hit).stroke(aqua, lineWidth: stroke)
        }.rotationEffect(.degrees(-90)).padding(stroke / 2).frame(width: height, height: height)
            .accessibilityHidden(true)
    }

    private func figure(_ name: String, _ value: String, @ViewBuilder chart: () -> some View) -> some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 0) {
                Text(name).font(.system(size: narrow ? 11.5 : 12, weight: .medium)).foregroundStyle(secondaryInk)
                    .frame(height: 16)
                Spacer(minLength: 0)
                UsageFigures.amount(value, size: narrow ? 20 : 23)
            }.fixedSize(horizontal: true, vertical: false)
            chart().frame(maxWidth: .infinity, alignment: .trailing)
        }.frame(maxWidth: .infinity, minHeight: height, maxHeight: height, alignment: .leading)
            .contentShape(Rectangle()).accessibilityElement(children: .combine)
    }
}

struct OverviewTokenBar: View {
    static let height: CGFloat = 67
    let tiers: [TierTokens]
    let tip: HoverTip
    let width: CGFloat
    let open: (String) -> Void
    @State private var highlighted: String?

    // Tiers arrive largest first. Pin tiny segments to 10 points before dividing the remaining width.
    static func widths(_ tiers: [TierTokens], in width: CGFloat) -> [CGFloat] {
        var weights = tiers.map { sqrt(CGFloat($0.tokens)) }
        var remaining = weights.reduce(0, +)
        var available = width - 2 * CGFloat(max(0, tiers.count - 1))
        for index in weights.indices.reversed() {
            let weight = weights[index]
            let size = max(10, available * weight / remaining)
            weights[index] = size
            remaining -= weight
            available -= size
        }
        return weights
    }

    static func showsLabel(in segmentWidth: CGFloat) -> Bool {
        segmentWidth >= 38
    }

    var body: some View {
        Group {
            if tiers.isEmpty {
                Text("No usage in this range").hintLabel()
            } else {
                let widths = Self.widths(tiers, in: width)
                ScrollView(.horizontal) {
                    HStack(alignment: .top, spacing: 2) {
                        ForEach(Array(tiers.enumerated()), id: \.element.id) { i, tier in
                            column(tier, width: widths[i], first: i == 0, last: i == tiers.count - 1)
                        }
                    }
                }.scrollIndicators(.hidden)
            }
        }.frame(width: width, height: Self.height)
    }

    private func column(_ tier: TierTokens, width: CGFloat, first: Bool, last: Bool) -> some View {
        let band = UnevenRoundedRectangle(
            topLeadingRadius: first ? 5 : 0, bottomLeadingRadius: first ? 5 : 0,
            bottomTrailingRadius: last ? 5 : 0, topTrailingRadius: last ? 5 : 0)
        return Button { open(tier.model) } label: {
            VStack(spacing: 5) {
                band.fill(tier.tone.color).frame(height: 14)
                    .overlay { if highlighted == tier.id { band.strokeBorder(primaryInk, lineWidth: 1.5) } }
                if Self.showsLabel(in: width) {
                    VStack(spacing: 0) {
                        Text(tier.title).fontWeight(.semibold).truncationMode(.tail)
                        Text(compact(tier.tokens, digits: 3)).padding(.top, 2)
                        Text(tier.percentage).font(.system(size: 11.5)).foregroundStyle(secondaryInk)
                    }.font(.system(size: 12, weight: .medium)).lineLimit(1).monospacedDigit()
                        .frame(width: width, height: 48)
                        .background(highlighted == tier.id ? secondaryInk.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 6))
                }
            }.frame(width: width).contentShape(Rectangle())
        }.buttonStyle(.plain)
            .onHover { inside in
                if inside { highlighted = tier.id } else if highlighted == tier.id { highlighted = nil }
            }
            .tip(tip) { .init(tier.title, [("Tokens", number(tier.tokens)), ("Share of tokens", tier.percentage)]) }
            .accessibilityLabel("Open \(tier.title) in Model")
            .accessibilityValue("\(number(tier.tokens)) tokens, \(tier.percentage)")
    }
}

extension UsageTotal {
    init(_ total: OverviewReport.Total) {
        (tokens, input, output, cached) = (total.tokens, total.input, total.output, total.cached)
        (sent, received) = (total.bytes[0], total.bytes[1])
        (responses, unpriced, usd) = (total.responses, total.unpriced, total.usd)
        joined = false
    }
}
