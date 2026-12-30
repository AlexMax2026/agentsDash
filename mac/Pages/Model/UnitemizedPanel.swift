import SwiftUI

// What Claude Code counted in its runs and did not itemize. It belongs to no response, so there is
// no agent, effort, session or time of it to show.
struct UnitemizedPanel: View {
    @ObservedObject var m: AppState
    let usage: Unitemized
    let periods: UsagePeriods
    let tip: HoverTip

    var body: some View {
        VStack(spacing: 0) {
            PanelHead(title: "Details", m: m)
            Hairline()
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    identity
                    Hairline()
                    if let part = usage.costShare {
                        costs(part)
                        Hairline()
                    }
                    reasons
                    Hairline()
                    bars
                    Hairline()
                    models
                    Hairline()
                    makeup
                }.font(.system(size: 12)).monospacedDigit()
            }
        }
    }

    private var label: SeriesLabel { .unitemized }

    private var identity: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 9) {
                SeriesMark(label: label, color: secondaryInk)
                Text(label.text).font(.system(size: 17, weight: .semibold)).lineLimit(1)
            }
            Text(["Claude Code", dates, "Counted since " + briefDay(usage.since)].joined(separator: " · "))
                .foregroundStyle(secondaryInk).fixedSize(horizontal: false, vertical: true)
            HStack(alignment: .top) {
                PanelFigure(name: "Tokens", value: compact(usage.total), help: number(usage.total) + " tokens")
                Spacer(minLength: 8)
                PanelFigure(name: "Est. cost", value: dollars(usage.usd), help: usage.costCoverage + searches)
                Spacer(minLength: 8)
                PanelFigure(
                    name: "Runs", value: number(usage.runs),
                    help: "Runs of Claude Code that ended in this range and counted more than their logs list")
                Spacer(minLength: 8)
                PanelFigure(
                    name: "Web searches", value: number(usage.searches),
                    help: "Searches that Claude Code counted and its logs do not list")
            }.padding(.top, 11)
        }.padding(.horizontal, 18).padding(.top, 16).padding(.bottom, 14)
    }

    private var dates: String {
        guard let first = periods.bars.first, let last = periods.bars.last else { return "" }
        return dateSpan(first.lowerBound, last.upperBound - 1)
    }

    private var searches: String {
        usage.searchUsd > 0 ? " \(dollars(usage.searchUsd)) of it for web searches, at $10 per 1,000." : ""
    }

    private func costs(_ part: Double) -> some View {
        let own = usage.usd ?? 0, color = SeriesTone.app("Claude Code").color
        return PanelSection(title: "Share of Claude Code", note: share(part) + " of the cost") {
            PartsBar(parts: [(color, usage.itemized), (secondaryInk, own)]).frame(height: 10)
            PartsKey(parts: [
                ("Itemized", dollars(usage.itemized), color, "Responses of Claude Code"),
                (label.text, dollars(own), secondaryInk, "In none of the totals of this page"),
            ])
        }
    }

    private var reasons: some View {
        PanelSection(title: "Usage sources") {
            reason("arrow.down.and.line.horizontal.and.arrow.up", "Compactions", " of long sessions")
            reason("clock", "Requests in the background", ", for example to search the web")
            reason("text.alignleft", "Answers without a final count", " in the log")
            Text("Claude Code counts them in the total of a run, but keeps no record of each. The total comes when the run ends, so it counts on that day.")
                .foregroundStyle(secondaryInk).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func reason(_ icon: String, _ name: String, _ rest: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: icon).frame(width: 16).accessibilityHidden(true)
            Text("\(Text(name).fontWeight(.medium).foregroundStyle(primaryInk))\(rest)")
                .foregroundStyle(secondaryInk).fixedSize(horizontal: false, vertical: true)
        }
    }

    private var bars: some View {
        PanelSection(title: periods.title, note: periods.peak(usage.bars).map { "Most: " + $0 } ?? "No usage") {
            PeriodBars(
                periods: periods, values: usage.bars, name: label.text, color: secondaryInk, tip: tip,
                scale: .tokens([], unitemized: usage)
            ).frame(height: 40)
        }
    }

    private var models: some View {
        let top = max(usage.models.compactMap(\.usd).max() ?? 0, .leastNormalMagnitude)
        return PanelSection(title: "Models") {
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 0) {
                ForEach(usage.models) { model in
                    GridRow {
                        ModelName(id: model.name).fontWeight(.semibold).fixedSize()
                        GeometryReader { geo in
                            RoundedRectangle(cornerRadius: 2).fill(m.tone(model.name, byApp: false).color)
                                .frame(width: model.usd.map { max(2, geo.size.width * $0 / top) } ?? 0, height: 7)
                                .frame(maxHeight: .infinity)
                        }.accessibilityHidden(true)
                        Text(compact(model.tokens, digits: 3)).foregroundStyle(secondaryInk).gridColumnAlignment(.trailing)
                            .help(number(model.tokens) + " tokens")
                        Text(dollars(model.usd)).foregroundStyle(model.usd == nil ? secondaryInk : primaryInk)
                            .gridColumnAlignment(.trailing)
                    }.frame(height: 27)
                }
            }.lineLimit(1)
        }
    }

    private var makeup: some View {
        PanelSection(title: "Token makeup", note: usage.cachedShare.map { share($0) + " of input cached" } ?? "") {
            TokenMakeup(
                reads: usage.tokens.read, writes: usage.tokens.write, new: usage.tokens.new, output: usage.tokens.output,
                tone: .neutral, missing: "")
        }
    }
}
