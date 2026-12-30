import SwiftUI

struct ModelPage: View {
    @ObservedObject var m: AppState
    let evaluations: EvalStore
    @StateObject private var tip = HoverTip()

    var body: some View {
        // Keep the last report on screen while a new range loads. Its own dates label the bars.
        let previous = m.currentReport == nil
        VStack(spacing: 0) {
            ReportStatus(issue: previous ? m.historyIssue : nil, previous: previous && m.data != nil)
            if let report = m.data, let models = report.modelUsage, let edges = m.lastQuery?.edges {
                content(report, models, UsagePeriods(edges: edges))
                    .disabled(previous)
                    .allowsHitTesting(!previous)
            } else if let issue = m.readIssue {
                UnreadIndex(reason: issue)
            } else {
                ProgressView("Reading model usage…").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .coordinateSpace(.named(HoverTip.space))
        .overlay { HoverTipLayer(tip: tip) }
    }

    private func content(_ report: Report, _ models: [ModelUsage], _ periods: UsagePeriods) -> some View {
        GeometryReader { geo in
            let chosen = m.view.models.shown(in: models)
            let unitemized = m.view.models.showsUnitemized ? report.unitemized : nil
            let open = !chosen.isEmpty || unitemized != nil
            let panel = open ? min(520, max(384, (geo.size.width * 0.32).rounded())) : 0
            HStack(spacing: 0) {
                ModelTable(
                    m: m, report: report, models: models, chosen: Set(chosen.map(\.name)), open: open,
                    periods: periods, tip: tip, width: geo.size.width - (open ? panel + 0.7 : 0))
                if open {
                    Hairline(vertical: true)
                    Group {
                        if let unitemized {
                            UnitemizedPanel(m: m, usage: unitemized, periods: periods, tip: tip)
                        } else {
                            ModelPanel(m: m, evaluations: evaluations, models: chosen, periods: periods, tip: tip)
                        }
                    }.frame(width: panel)
                }
            }
        }
    }
}

struct EffortBar: View {
    let parts: [EffortShare]
    let tone: SeriesTone
    let height: CGFloat

    var body: some View {
        GeometryReader { geo in
            // A small share stays visible, so the rest scales to what is left.
            let floor = 3.0
            let free = max(0, geo.size.width - CGFloat(max(0, parts.count - 1)) * 1.5 - CGFloat(parts.count) * floor)
            HStack(spacing: 1.5) {
                ForEach(parts) { part in
                    RoundedRectangle(cornerRadius: 1.5).fill(tone.heat(part.shade))
                        .frame(width: floor + free * part.share)
                        .help([part.label, share(part.share), countLabel(part.stats.responses, "response")]
                            .joined(separator: " · "))
                }
            }
        }.frame(height: height).accessibilityElement(children: .ignore)
            .accessibilityLabel(parts.map { $0.label + " " + share($0.share, digits: 0) }.joined(separator: ", "))
    }
}
