import SwiftUI

// One filtered report supplies the pinned header, model rows and usage chart. A session with subagents
// reads them all, and the scope switch shows the whole, the main agent or the subagents.
struct SessionSummary: View {
    @ObservedObject var m: AppState
    let row: SessionRow
    // The session of the row with its subagents, when it has any.
    var family: SessionGroup?
    @Binding var report: Report?
    var available: CGFloat = .infinity
    var raw = false
    @Environment(\.sessionLayout) private var layout
    @State private var modelsOpen: Bool?
    @FocusState private var disclosureFocused: Bool
    @StateObject private var tip = HoverTip()
    @State private var problem: String?
    @State private var scope = SessionPart.whole.rawValue
    @State private var allSubagents = false

    // Late records can change the totals without moving the last call.
    private struct Request: Equatable {
        let query: Scope?
        let events: Int
    }

    private var whole: SessionGroup? { family?.root.id == row.id ? family : nil }
    // Only a report of the whole session tells its parts apart.
    private var parts: SubagentUsage? { whole == nil ? nil : report?.subagents }
    private var part: SessionPart { parts == nil ? .whole : SessionPart(rawValue: scope) ?? .whole }

    var body: some View {
        VStack(spacing: 0) {
            if let family {
                SessionSplit(family: family, row: row, open: { m.view.sessionID = $0.id }) {
                    if whole == nil { m.view.sessionID = family.root.id } else { allSubagents = true }
                }
                Hairline()
            }
            if let report, let models = report.modelUsage, !models.isEmpty {
                let open = modelsOpen ?? layout.showsModels(count: models.count, available: available, raw: raw)
                HStack(spacing: 0) {
                    if parts != nil {
                        Segments(items: SessionPart.allCases.map(\.rawValue), value: $scope).padding(.leading, 19)
                            .accessibilityLabel("Scope")
                    }
                    disclosure(models, report: report, open: open).focused($disclosureFocused)
                    if modelsOpen != nil {
                        Button("Auto") {
                            modelsOpen = nil
                            disclosureFocused = true
                        }.buttonStyle(GlassCommand()).padding(.trailing, 19)
                            .help("Fit models to available height")
                    }
                }.background(secondaryInk.opacity(0.04))
                if open {
                    // In a session with subagents the Main and Sub columns split each model between them.
                    GeometryReader { geo in
                        ModelTable(m: m, report: report, models: models, chosen: [], open: false, periods: nil,
                                   tip: tip, width: geo.size.width)
                    }.frame(height: ModelColumns.sessionHeight(rows: models.count))
                }
                Hairline()
            }
            GeometryReader { geo in
                let mix = Self.mixWidth(geo.size.width)
                HStack(spacing: 0) {
                    Group {
                        if let report {
                            Trend(m: m, report: report, inset: layout.inset, compactInset: geo.size.width < 744,
                                  parts: parts.map { series(report, $0) }, cache: CacheTrend(report, part: part))
                                .id(part)
                        } else if let problem {
                            Blank(title: "Could not read this session", reason: problem, compact: true)
                        } else {
                            ProgressView()
                        }
                    }.frame(width: geo.size.width - mix, height: geo.size.height)
                    Hairline(vertical: true)
                    let stats = chosen
                    SessionMix(
                        data: stats, uncached: parts == nil ? row.uncached : uncached(stats),
                        inset: layout.inset
                    ).padding(.horizontal, mix < 332 ? 14 : 19)
                }
            }.frame(height: layout.usage)
            Hairline()
            if let whole {
                SubagentTable(family: whole, all: $allSubagents) { m.view.sessionID = $0.id }
                Hairline()
            }
        }.coordinateSpace(.named(HoverTip.space))
            .overlay { HoverTipLayer(tip: tip) }
            .task(id: Request(query: m.sessionQuery(row, family: family), events: whole?.stats?.events ?? row.stats.events)) {
                await load()
            }
    }

    static func mixWidth(_ page: CGFloat) -> CGFloat { min(480, max(290, page * 0.352)) }

    private var chosen: Stats {
        guard let report, let parts else { return whole?.stats ?? row.stats }
        switch part {
        case .whole: return report.total
        case .main: return report.total.without(parts.total)
        case .subagents: return parts.total
        }
    }

    // Logs that tell uncached input tell it for every part.
    private func uncached(_ stats: Stats) -> Int? {
        guard row.uncached != nil, let input = stats.input else { return nil }
        return max(0, input - (stats.cached ?? 0) - (stats.written ?? 0))
    }

    // The main agent sits below the subagents on the same token scale.
    private func series(_ report: Report, _ parts: SubagentUsage) -> [Series] {
        func measure(_ stats: Stats) -> Double { Double(stats.tokens ?? 0) }
        func make(_ name: String, _ values: [Double], _ color: Color, _ total: Double) -> Series {
            Series(name: name, label: SeriesLabel(text: name, logo: nil), values: values, color: color, total: total)
        }
        let byStart = Dictionary(parts.points.map { ($0.start, measure($0.stats)) }, uniquingKeysWith: +)
        let sub = report.points.map { byStart[$0.start] ?? 0 }
        let main = zip(report.points, sub).map { max(0, measure($0.stats) - $1) }
        return [
            part != .subagents
                ? make("Main agent", main, mainAgentTint, max(0, measure(report.total) - measure(parts.total))) : nil,
            part != .main ? make("Subagents", sub, subagentTint, measure(parts.total)) : nil,
        ].compactMap { $0 }
    }

    private func disclosure(_ models: [ModelUsage], report: Report, open: Bool) -> some View {
        let names = models.map { ModelFamily.shortName($0.name).known }.joined(separator: " · ")
        // Model rows describe what the report read, so the line beside them does too. The scope switch narrows it.
        let stats = parts == nil ? report.total : chosen
        return Button { modelsOpen = !open } label: {
            HStack(spacing: 8) {
                Image(systemName: open ? "chevron.down" : "chevron.right").foregroundStyle(secondaryInk).frame(width: 12)
                Text(countLabel(models.count, "model")).fontWeight(.semibold).fixedSize()
                Text(names).hintLabel().help(names)
                Spacer(minLength: 0)
                Text(compact(stats.tokens) + " tokens").fontWeight(.medium).fixedSize()
                Text(dollars(stats.cost)).foregroundStyle(secondaryInk).fixedSize()
                    .help(costNote)
            }.lineLimit(1).monospacedDigit().font(.system(size: 12.5)).padding(.horizontal, 19)
                .frame(height: layout.modelBar).contentShape(Rectangle())
        }.buttonStyle(.plain)
            .accessibilityValue(open ? "Expanded" : "Collapsed").help(open ? "Hide model details" : "Show model details")
    }

    private func load() async {
        guard let query = m.sessionQuery(row, family: family) else { return }
        do {
            let result = try await m.report(query)
            guard !Task.isCancelled else { return }
            report = result
            problem = nil
        } catch {
            if !Task.isCancelled && report == nil { problem = error.localizedDescription }
        }
    }
}

struct SessionMix: View {
    let data: Stats
    let uncached: Int?
    var inset: CGFloat = 14
    @State private var selected: String?

    private var tokenParts: [MixPart] {
        func part(_ name: String, _ value: Int?, _ color: Color) -> MixPart {
            MixPart(name: name, value: value ?? 0, color: color, help: "\(number(value)) tokens")
        }
        guard let uncached else {
            return [part("Input", data.input, aqua), part("Output", data.output, peach)]
        }
        return [
            part("Cached", data.cached, aqua), part("Cache write", data.written, mauve),
            part("Uncached", uncached, gold), part("Output", data.output, peach),
        ]
    }

    var body: some View {
        MixRing(parts: tokenParts, folds: false, total: data.tokens, format: { compact($0) }, selected: $selected) {
            Text("Tokens").font(.system(size: 13, weight: .semibold))
            Spacer(minLength: 8)
            MixTotals(input: data.input, output: data.output)
        }.padding(.vertical, inset)
    }
}
