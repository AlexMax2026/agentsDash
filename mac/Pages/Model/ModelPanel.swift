import SwiftUI

struct ModelPanel: View {
    @Environment(\.dashboardHeight) private var height
    @ObservedObject var m: AppState
    let evaluations: EvalStore
    let models: [ModelUsage]
    let periods: UsagePeriods
    let tip: HoverTip

    var body: some View {
        VStack(spacing: 0) {
            PanelHead(
                title: models.count > 1 ? "Compare" : "Details",
                hint: models.count > 1 ? "Up to \(ModelSelection.limit) models" : "Check another model to compare",
                m: m)
            Hairline()
            if models.count > 1 {
                ScrollView { ModelComparison(m: m, models: models, periods: periods, tip: tip) }
            } else {
                let model = models[0]
                ScrollView {
                    ModelDetails(m: m, evaluations: evaluations, model: model, periods: periods, tip: tip)
                }.id(model.name)
                Hairline()
                HStack(spacing: 8) {
                    Button("Show sessions") { m.showSessions(for: model.name) }
                    Button("Open in History") { m.openHistory(for: model.name) }
                    Spacer()
                }.disabled(model.name.isEmpty).buttonStyle(GlassCommand()).font(.system(size: 12))
                    .padding(.horizontal, 19).frame(height: height < 690 ? 40 : 44)
            }
        }
    }
}

private struct ModelDetails: View {
    @Environment(\.dashboardHeight) private var height
    @ObservedObject var m: AppState
    let evaluations: EvalStore
    let model: ModelUsage
    let periods: UsagePeriods
    let tip: HoverTip
    @State private var evaluation = "—"

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            identity
            Hairline()
            bars
            Hairline()
            makeup
            Hairline()
            effort
            Hairline()
            projects
            Hairline()
            facts
        }.font(.system(size: 12)).monospacedDigit()
            .task(id: model.name) { evaluation = await latestEvaluation() }
    }

    private var used: String {
        guard let first = model.stats.first, let last = model.stats.last else { return "" }
        return dateSpan(first, last)
    }

    private var identity: some View {
        let stats = model.stats
        let label = SeriesLabel(model.name, byApp: false)
        return VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 9) {
                SeriesMark(label: label, color: m.tone(model.name, byApp: false).color)
                Text(label.text).font(.system(size: 17, weight: .semibold)).lineLimit(1)
            }
            Text([model.name.known, model.apps.map(agentName).joined(separator: ", "), used, "First seen " + model.firstSeenDate]
                .joined(separator: " · "))
                .foregroundStyle(secondaryInk).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
            HStack(alignment: .top) {
                PanelFigure(name: "Tokens", value: compact(stats.tokens), help: number(stats.tokens) + " tokens")
                Spacer(minLength: 8)
                PanelFigure(name: "Est. cost", value: dollars(stats.cost), help: priceCoverage(stats, unit: "response"))
                Spacer(minLength: 8)
                PanelFigure(name: "Responses", value: number(stats.responses), help: "Completed model responses in this range")
                Spacer(minLength: 8)
                PanelFigure(name: "Sessions", value: number(stats.threads), help: "Distinct sessions that used this model")
            }.padding(.top, height < 690 ? 6 : 9)
            ModelPriceRow(m: m, model: model).padding(.top, height < 690 ? 6 : 9)
        }.padding(.horizontal, 19).padding(.vertical, height < 690 ? 9 : 12)
    }

    private var bars: some View {
        PanelSection(title: periods.title, note: periods.peak(model.bars).map { "Most: " + $0 } ?? "No usage") {
            PeriodBars(
                periods: periods, values: model.bars, name: ModelFamily.shortName(model.name).known,
                color: m.tone(model.name, byApp: false).color, tip: tip, scale: .tokens([model])
            ).frame(height: 40)
        }
    }

    private var makeup: some View {
        let stats = model.stats
        return PanelSection(title: "Token makeup", note: stats.cachedShare.map { share($0) + " of input cached" } ?? "") {
            TokenMakeup(
                reads: stats.cached, writes: stats.written, new: stats.newInput, output: stats.output,
                tone: m.tone(model.name, byApp: false), missing: model.logs + " do not report this value.")
            if let note = stats.outputNote { Note(text: note) }
        }
    }

    private var effort: some View {
        let parts = model.efforts
        let top = max(0.0001, parts.map(\.share).max() ?? 0)
        let color = m.tone(model.name, byApp: false).color
        return VStack(spacing: 0) {
            effortRow(Text("Effort").font(.system(size: 13, weight: .semibold)).foregroundStyle(primaryInk),
                      "Responses", "Avg. output", "Avg. cost").foregroundStyle(secondaryInk).frame(height: 24)
            ForEach(parts) { part in
                Hairline()
                effortRow(
                    HStack(spacing: 8) {
                        Text(part.label).frame(width: 76, alignment: .leading)
                        Capsule().fill(line).frame(width: 50, height: 5).overlay(alignment: .leading) {
                            Capsule().fill(color).frame(width: 50 * part.share / top, height: 5)
                        }.accessibilityHidden(true)
                    },
                    number(part.stats.responses), number(part.stats.outputPerResponse.map { Int($0.rounded()) }),
                    part.stats.cost == nil ? "—" : dollars(part.stats.costPerResponse)
                ).frame(height: 27)
            }
        }.padding(.horizontal, 18).padding(.vertical, 12)
    }

    private func effortRow(_ name: some View, _ responses: String, _ output: String, _ cost: String) -> some View {
        HStack(spacing: 6) {
            name.frame(maxWidth: .infinity, alignment: .leading)
            Text(responses).frame(width: 66, alignment: .trailing)
            Text(output).frame(width: 70, alignment: .trailing)
            Text(cost).frame(width: 60, alignment: .trailing)
        }.lineLimit(1)
    }

    private var projects: some View {
        PanelSection(title: "Top projects") {
            ForEach(model.projects) { project in
                HStack(spacing: 10) {
                    Text(project.name.isEmpty ? "No project" : project.name).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 0)
                    if let part = project.stats.tokens, let total = model.stats.tokens, total > 0 {
                        Text(share(Double(part) / Double(total), digits: 0)).foregroundStyle(secondaryInk)
                    }
                    Text(compact(project.stats.tokens)).frame(width: 62, alignment: .trailing)
                }
            }
        }
    }

    private var facts: some View {
        let stats = model.stats
        let untimed = model.logs + " do not record response timing."
        return PanelSection(title: "Timing and identity") {
            fact("First token", stats.ttft == nil ? nil : formatted(stats, "First token"),
                 stats.ttft == nil ? untimed : "Average of responses that report it")
            fact("Output rate", stats.speed == nil ? nil : formatted(stats, "Output rate"),
                 stats.speed == nil ? untimed : "Output tokens divided by turn time, including tools and waits")
            HStack {
                Text("Requested and returned ID").foregroundStyle(secondaryInk)
                Spacer(minLength: 10)
                Text(model.identity.title).fontWeight(model.identity == .unconfirmed ? .regular : .semibold)
                    .foregroundStyle(
                        model.identity == .same ? aqua : model.identity == .different ? gold : secondaryInk)
            }.help(model.identityNote)
            HStack(spacing: 10) {
                Text("Fingerprint evaluation").foregroundStyle(secondaryInk)
                Spacer(minLength: 0)
                Text(evaluation).foregroundStyle(secondaryInk).lineLimit(1).truncationMode(.middle).help(evaluation)
                Button("Evaluate  ›") {
                    evaluations.prepare(model.name)
                    m.navigate(.fingerprints)
                }.buttonStyle(.plain).foregroundStyle(aqua).fixedSize()
                    .help("Open a new evaluation with this model ID")
            }
        }
    }

    private func fact(_ name: String, _ value: String?, _ help: String) -> some View {
        HStack {
            Text(name).foregroundStyle(secondaryInk)
            Spacer(minLength: 10)
            Text(value ?? "Not reported").foregroundStyle(value == nil ? secondaryInk : primaryInk)
        }.help(help)
    }

    private func latestEvaluation() async -> String {
        do {
            guard let run = try await evaluations.latestRun(of: model.name) else { return "Not evaluated" }
            let result = run.publicLeader.map { "Top match " + ModelFamily.shortName($0) } ?? run.status
            return run.ownerLabel + result + " · " + shortDay(Date(ms: run.started))
        } catch { return "Unavailable" }
    }
}

private struct ModelComparison: View {
    @Environment(\.dashboardHeight) private var height
    private var rowHeight: CGFloat { min(54, max(41, height * 0.048)) }
    @ObservedObject var m: AppState
    let models: [ModelUsage]
    let periods: UsagePeriods
    let tip: HoverTip

    private struct Metric {
        let name: String
        let value: (Stats) -> Double?
        let format: (Double) -> String
        var missing = "Not reported"
    }
    private static let totals = [
        Metric(name: "Tokens", value: { $0.tokens.map(Double.init) }, format: { compact(Int($0), digits: 3) }),
        Metric(name: "Est. cost", value: \.cost, format: { dollars($0) }, missing: "Unpriced"),
        Metric(name: "Cost per response", value: \.costPerResponse, format: { dollars($0) }, missing: "Unpriced"),
        Metric(name: "Tokens per response", value: \.tokensPerResponse, format: { compact(Int($0.rounded())) }),
        Metric(name: "Output per response", value: \.outputPerResponse, format: { number(Int($0.rounded())) }),
        Metric(name: "Cached input", value: \.cachedShare, format: { share($0) }),
    ]
    private static let activity = [
        Metric(name: "Responses", value: { Double($0.responses) }, format: { number(Int($0)) }),
        Metric(name: "Sessions", value: { Double($0.threads) }, format: { number(Int($0)) }),
        Metric(name: "First token", value: { $0.ttft.map(Double.init) }, format: { number(Int($0)) + " ms" }),
        Metric(name: "Output rate", value: \.outputPerMinute, format: { tokenRate($0) }),
    ]

    var body: some View {
        let tokenScale = ModelBarScale.tokens(models)
        VStack(alignment: .leading, spacing: 0) {
            row("") { model in
                HStack(spacing: 6) {
                    let label = SeriesLabel(model.name, byApp: false)
                    SeriesMark(label: label, color: tone(model).color)
                    Text(label.text).font(.system(size: 13, weight: .semibold)).lineLimit(2)
                }.help(model.name.known)
            }.frame(height: 44)
            Hairline()
            row(periods.title) { model in
                PeriodBars(
                    periods: periods, values: model.bars, name: ModelFamily.shortName(model.name).known,
                    color: tone(model).color, tip: tip, scale: tokenScale
                ).frame(height: 34)
            }.frame(height: 54).help("Selected models share a square root scale.")
            Hairline()
            row("First seen") { Text($0.firstSeenDate).font(.system(size: 13, weight: .medium)) }.frame(height: 36)
            ForEach(Self.totals, id: \.name) { metric($0) }
            Hairline()
            row("Effort mix") { model in
                let parts = model.efforts
                VStack(alignment: .leading, spacing: 5) {
                    EffortBar(parts: parts, tone: tone(model), height: 8)
                    Text(EffortShare.leading(parts)).foregroundStyle(secondaryInk)
                }
            }.frame(height: rowHeight).help("Share of responses at each effort, from low to max")
            Hairline()
            row("Agent mix") { agents($0) }.frame(height: rowHeight)
                .help("Share of the cost of main sessions and of subagents")
            ForEach(Self.activity, id: \.name) { metric($0) }
            Hairline()
            Note(text: "Averages depend on the work given to each model. They do not rank quality.").padding(.top, 14)
        }.font(.system(size: 12)).monospacedDigit().padding(.horizontal, 18).padding(.bottom, 16)
    }

    private func tone(_ model: ModelUsage) -> SeriesTone { m.tone(model.name, byApp: false) }

    @ViewBuilder private func metric(_ metric: Metric) -> some View {
        let top = max(models.compactMap { metric.value($0.stats) }.max() ?? 0, .leastNormalMagnitude)
        Hairline()
        row(metric.name) { model in
            let value = metric.value(model.stats)
            VStack(alignment: .leading, spacing: 5) {
                Text(value.map(metric.format) ?? metric.missing)
                    .font(.system(size: value == nil ? 11.5 : 13, weight: value == nil ? .regular : .medium))
                    .foregroundStyle(value == nil ? secondaryInk : primaryInk).minimumScaleFactor(0.88)
                GeometryReader { geo in
                    if let value {
                        Capsule().fill(line).overlay(alignment: .leading) {
                            Capsule().fill(tone(model).color).frame(width: geo.size.width * value / top)
                        }
                    }
                }.frame(height: 4).accessibilityHidden(true)
            }
        }.frame(height: rowHeight)
    }

    // The larger part goes in words, as in the effort mix.
    private func agents(_ model: ModelUsage) -> some View {
        let main = model.matrix.agents[0], sub = model.matrix.agents[1], usd = main + sub
        let parts = [("Main", main / max(usd, .leastNormalMagnitude), 6), ("Sub", sub / max(usd, .leastNormalMagnitude), 2)]
        return VStack(alignment: .leading, spacing: 5) {
            GeometryReader { geo in
                HStack(spacing: 1.5) {
                    ForEach(parts.filter { $0.1 > 0 }, id: \.0) { part in
                        RoundedRectangle(cornerRadius: 1.5).fill(tone(model).heat(part.2))
                            .frame(width: max(3, (geo.size.width - 1.5) * part.1))
                    }
                }
            }.frame(height: 8).accessibilityHidden(true)
            Text(usd > 0 ? parts.max { $0.1 < $1.1 }.map { $0.0 + " " + share($0.1, digits: 0) }! : "Unpriced")
                .foregroundStyle(secondaryInk)
        }
    }

    private func row<Cell: View>(_ name: String, @ViewBuilder cell: @escaping (ModelUsage) -> Cell) -> some View {
        HStack(spacing: 10) {
            Text(name).foregroundStyle(secondaryInk).fixedSize(horizontal: false, vertical: true)
                .frame(width: 78, alignment: .leading)
            ForEach(models) { model in
                cell(model).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }
}
