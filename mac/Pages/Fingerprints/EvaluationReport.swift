import Charts
import SwiftUI

@ViewBuilder private func reportScroll<Content: View>(
    _ axis: Axis.Set = .vertical, @ViewBuilder content: () -> Content
) -> some View {
    ScrollView(axis, content: content)
}

struct EvaluationReport: View {
    @ObservedObject var store: EvalStore
    @Environment(\.dashboardHeight) private var windowHeight
    let detail: EvalDetail
    @State private var version = 0
    @State private var publicTab = "Evidence"
    @AppStorage(ViewSelection.reportTab) private var tab = "Evidence"
    @State private var clear = false
    private var run: EvalRun { detail.run }
    private var selected: EvalDetail.Version? {
        detail.reports.first { $0.id == version } ?? detail.reports.first
    }
    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Caption(name: "\(run.runLabel)   \(run.config.model)", icon: "touchid")
                Text((run.readOnly ? run.ownerLabel : "") + "\(agentName(run.config.entry))  ·  \(run.config.tier)").hintLabel()
                Spacer()
                Button("Export JSON") { store.save(run) }.disabled(store.busy)
                Button("Done") { store.sheet = nil }.keyboardShortcut(.cancelAction).disabled(store.busy)
            }.buttonStyle(GlassCommand()).bar(52)
            Hairline()
            EvalIssue(store: store)
            if let report = selected {
                HStack {
                    if run.config.usesPublicBank {
                        Segments(items: ["Evidence", "Samples"], value: $publicTab)
                    } else if run.readOnly {
                        Segments(items: ["Evidence", "Trend", "Samples"], value: $tab)
                    } else {
                        Segments(items: ["Evidence", "Trend", "Calibration", "Samples"], value: $tab)
                    }
                    Spacer()
                    Picker("Report", selection: $version) {
                        ForEach(detail.reports) { row in
                            Text("#\(row.id) · \(stamp(row.created))").tag(row.id)
                        }
                    }.frame(width: 295)
                }.bar(48)
                reportScroll {
                    VStack(alignment: .leading, spacing: 13) {
                        switch run.config.usesPublicBank ? publicTab : tab {
                        case "Trend": EvalTrend(store: store, detail: detail)
                        case "Calibration" where !run.readOnly: CalibrationPanel(store: store, detail: detail)
                        case "Samples": samples
                        default: evidence(report.result)
                        }
                    }.frame(maxWidth: .infinity, alignment: .leading).padding(20)
                }
            }
            Hairline()
            HStack {
                if run.readOnly {
                    Text(run.asOf.map { "As of " + stamp($0) } ?? "").hintLabel()
                } else if run.pruned == 1 {
                    Text("Summary only · cannot rescore").hintLabel()
                } else {
                    Button("Clear samples…") { clear = true }
                    if !run.config.usesPublicBank {
                        Button("Rescore") { store.change("rescore", EvalRequest(id: run.id)) }
                            .help("Create a new report against the current library using retained features.")
                    }
                }
                Spacer()
                if store.busy { ProgressView().controlSize(.small) }
                if run.readOnly {
                    Text("The answers are on \(run.origin?.name ?? "the computer that ran this evaluation").").hintLabel()
                } else if run.config.entry == "Direct API" && run.config.client == store.index?.client
                    && run.config.tools == "None" && run.config.context == "Fixed"
                {
                    Button("Review retest…") { store.retest(run) }.prominentCommand()
                } else if run.config.signedIn && run.job != 0 {
                    Button("Test again…") { store.retest(run) }.prominentCommand()
                } else {
                    Text("Retest in the same isolated client and import a new run.").hintLabel()
                }
            }.buttonStyle(GlassCommand()).bar(50).disabled(store.busy)
        }.frame(width: 870, height: min(740, windowHeight - 126))
            .onAppear {
                version = detail.reports.first?.id ?? 0
            }
            .onChange(of: detail.reports.first?.id) { _, id in version = id ?? 0 }
            .alert("Clear samples and disable rescoring?", isPresented: $clear) {
                Button("Cancel", role: .cancel) {}
                Button("Clear samples", role: .destructive) {
                    store.change("clean", EvalRequest(id: run.id, confirm: true, mode: "samples"))
                }
            } message: {
                Text("Aggregate features, reports, baselines and usage totals will remain.")
            }
    }

    @ViewBuilder private func evidence(_ result: EvalResult) -> some View {
        let p = result.profile
        let c = run.config
        HStack {
            Tag(title: result.status, color: evalTint(result.status))
            Text("\(p.valid) of \(p.count) valid").bold()
            Spacer()
            Text(c.usesPublicBank ? "Dubias · Fixed questions" : "Fixed questions · Library v\(result.referenceVersion)").hintLabel()
        }
        Text(c.route).textSelection(.enabled)
        Note(
            text:
                "\(stamp(run.started)) · \(run.state) · Client \(c.client) · Context \(c.context) · Tools \(c.tools) · Temperature \(c.temperature?.formatted() ?? "default") · Timeout \(c.timeout) s"
        )
        if run.parent > 0 { Text("Follow-up to run #\(run.parent)").hintLabel() }
        if !p.reasons.isEmpty { Text(evalCounts(p.reasons)).foregroundStyle(gold) }
        if c.usesPublicBank {
            publicEvidence(result)
        } else if c.tier == "Deep" {
            equalityEvidence(result.equality)
        }
        ForEach(result.findings, id: \.self) { finding in
            Label(finding, systemImage: "info.circle").font(.callout).foregroundStyle(secondaryInk)
        }
        Hairline()
        Pair(
            name: "Tokens / Estimated cost",
            value:
                "\(number(run.tokens))\(run.unknown > 0 ? "+ (partial)" : "")   /   \(evalMoney(run.cost))")
        if run.job != 0 && !c.signedIn {
            Pair(name: "Wire traffic", value: "↑ \(byteLabel(run.sent))    ↓ \(byteLabel(run.received))")
        }
        Pair(
            name: "Median first response chunk", value: run.latency.map { "\($0) ms" } ?? "Unavailable")
        Pair(name: "Model names returned by the provider", value: evalCounts(p.returned).known)
        if !c.signedIn { Pair(name: "Service fingerprints", value: evalCounts(p.fingerprints).known) }
        if !c.usesPublicBank {
            Pair(name: "Distance between two halves of this run", value: evalDistance(p.stability))
            Note(text: "Distances range from 0 to 1. A smaller distance means more similar answers or token counts.")
        }
        if c.tier == "Deep" {
            Pair(name: "Short answers with one reported output token", value: number(p.singleToken))
        }
        if let time = result.onset {
            Pair(name: "First deviation", value: stamp(time))
            Pair(name: "Observed span", value: "\(max(0, run.started-time)/60000) min")
        }
        if let time = result.recovery { Pair(name: "Recovery", value: stamp(time)) }
        if !c.usesPublicBank { localReferences(result) }
        Hairline()
        Caption(name: "Question results", icon: "list.bullet.rectangle")
        ForEach(p.parts.keys.sorted(), id: \.self) { key in
            if let part = p.parts[key] {
                HStack {
                    Text(evidenceName(key)).frame(width: 170, alignment: .leading)
                    VStack(alignment: .leading) {
                        if let labels = result.choices?[key] {
                            Text(labels.replacingOccurrences(of: " ", with: " / ")).hintLabel()
                        }
                        Text(probeValue(key, part, p)).foregroundStyle(aqua)
                    }
                    Spacer()
                    Text("\(part.n) valid · \(part.failed) failed").hintLabel()
                    Text(part.latency.map { "\($0) ms" } ?? "—").frame(width: 78, alignment: .trailing)
                }.monospacedDigit()
            }
        }
    }
    @ViewBuilder private func publicEvidence(_ result: EvalResult) -> some View {
        Hairline()
        if let ranking = result.dubias {
            HStack {
                Caption(name: "Dubias public reference bank", icon: "books.vertical", count: ranking.models)
                Spacer()
                Text("Snapshot \(ranking.builtAt.prefix(10))").hintLabel()
            }
            if let reason = ranking.reason {
                Text(reason).foregroundStyle(gold)
            } else {
                Pair(name: "Requested ID · \(run.config.model)",
                     value: ranking.requestedRank.map { "Rank \($0) of \(ranking.models)" } ?? "No exact ID in this bank")
                ForEach(ranking.top.indices, id: \.self) { i in
                    let entry = ranking.top[i]
                    HStack {
                        Text("#\(i + 1)").foregroundStyle(secondaryInk)
                        Text(entry.model).fontWeight(.semibold).textSelection(.enabled)
                        Text(entry.family).hintLabel()
                        Spacer()
                        Text("Score \(evalDistance(entry.score))").monospacedDigit()
                    }
                }
                Note(text: "Higher scores rank closer within this bank. Scores are not probabilities. A missing model or a different client can change the ranking. Verify the provider independently.")
            }
            DisclosureGroup("Method and license") {
                Pair(name: ranking.method, value: result.scorer)
                Note(text: ranking.license)
            }
        } else {
            Note(text: "No public ranking. All three sequences must be valid and the round must finish successfully.")
        }
    }
    @ViewBuilder private func equalityEvidence(_ test: EvalResult.Equality?) -> some View {
        Hairline()
        HStack {
            Caption(name: "Short-answer permutation test", icon: "waveform.path.ecg")
            Spacer()
            if let test {
                Tag(title: test.detected ? "Difference detected" : "No difference detected",
                    color: test.detected ? gold : secondaryInk)
            }
        }
        if let test {
            Pair(name: "Valid answers · this run / reference #\(test.source)",
                 value: "\(test.current) / \(test.reference)   ·   \(test.prompts) prompts")
            Pair(name: "MMD² \(evalDistance(test.mmdSquared))   ·   \(test.permutations) permutations",
                 value: "p = \(evalDistance(test.pValue))   ·   cutoff \(test.alpha.formatted())")
            Note(text: "A small p-value suggests the two sets of answers differ. This single comparison assumes independent replies. Repeated checks can raise false alarms. Neither outcome verifies model identity.")
        } else {
            Note(text: "Requires a separate calibrated Deep reference with stable short answers and at least 20 valid replies per prompt in each run. Rescore older runs after calibration.")
        }
    }
    @ViewBuilder private func localReferences(_ result: EvalResult) -> some View {
        Hairline()
        Caption(name: "Comparable references", icon: "scope", count: result.candidates.count)
        if result.candidates.isEmpty {
            Note(
                text: result.status == "Uncalibrated"
                    ? "Collect two independent runs under these conditions to calibrate a reference."
                    : "This run has insufficient comparable evidence. No ranking is available.")
        } else if result.candidates.contains(where: { $0.thresholds != nil }) {
            Note(
                text:
                    "Overall distance ranks references. A match requires every comparable category to stay within its own limit. Expand a reference to inspect the limits. Similarity cannot prove model identity."
            )
        } else {
            Note(text: "This older report used a single distance limit. Collect two new runs to recalibrate.")
        }
        ForEach(result.candidates, id: \.baseline) { item in
            DisclosureGroup {
                if let families = item.distance.families, let limits = item.thresholds {
                    ForEach(families.keys.sorted(), id: \.self) { key in
                        if let distance = families[key], let limit = limits[key] {
                            Pair(
                                name: evidenceName(key) + (distance > limit ? " · Outside" : " · Within"),
                                value: "\(evalDistance(distance))   /   limit \(evalDistance(limit))")
                        }
                    }
                } else {
                    Pair(name: "Overall limit", value: evalDistance(item.threshold))
                }
                Hairline()
                ForEach(item.distance.items.keys.sorted(), id: \.self) { name in
                    Pair(name: evidenceName(name), value: evalDistance(item.distance.items[name]))
                }
            } label: {
                HStack {
                    Text(item.model).bold()
                    Text("v\(item.baseline) · \(item.trusted ? "Trusted" : "Personal")").hintLabel()
                    Spacer()
                    Text("Distance \(evalDistance(item.distance.total))")
                    Tag(title: item.matched ? "Within" : "Outside", color: item.matched ? aqua : gold)
                }
            }
        }
    }
    private func probeValue(_ key: String, _ part: EvalProfile.Part, _ profile: EvalProfile) -> String {
        let v = part.values
        guard let first = v.first else { return "Unavailable" }
        if key == "Numbers", v.count == 380 {
            return
                "\(Int(v[365].rounded())) even · \(Int(v[366].rounded())) odd · \(Int(v[378].rounded())) adjacent repeats / reply"
        }
        if key.hasPrefix("Dubias/") {
            return "\(Int(first)) integers used for scoring"
        }
        if key.hasPrefix("Tokens/") {
            guard let base = profile.parts["Tokens/Control"]?.values.first else {
                return "\(Int(first)) tokens"
            }
            return "\(Int(first)) tokens · Δ \(Int(first-base))"
        }
        if key.contains("/") {
            return v.map { String(format: "%.0f", $0 * 100) }.joined(separator: " / ") + " %"
        }
        return first.formatted(.percent) + " correct"
    }
    @ViewBuilder private var samples: some View {
        if run.pruned == 1 {
            Note(text: "Samples were cleared. The report retains aggregate results.")
        } else {
            Note(
                text:
                    "First chunk is measured from dispatch through receipt of the first response body bytes. Raw replies are never saved."
            )
            LazyVStack(alignment: .leading, spacing: 10) {
                ForEach(detail.samples.indices, id: \.self) { i in
                    let s = detail.samples[i]
                    HStack {
                        Text("#\(i+1)  \(evidenceName(s.probe))").bold()
                        Tag(title: s.state, color: s.state == "Valid" ? aqua : gold)
                        Spacer()
                        Text("\(number(s.input)) in / \(number(s.output)) out")
                        Text("·  Cache \(number(s.cached)) read / \(number(s.written)) written").hintLabel()
                    }
                    let timing = "First chunk \(number(s.firstMs)) ms  ·  Total \(number(s.elapsed)) ms"
                    if run.config.signedIn {
                        Text("Returned ID \(s.returned.known)  ·  \(timing)").hintLabel()
                    } else {
                        Text(
                            "\(s.ip.known) · HTTP \(s.code == 0 ? "—" : String(s.code)) · \(s.returned.known) · \(s.fingerprint.known)"
                        ).hintLabel()
                        Text("\(timing)  ·  ↑ \(byteLabel(s.sent))  ↓ \(byteLabel(s.received))").hintLabel()
                    }
                    if let text = s.detail { Text(text).textSelection(.enabled).font(.body.monospaced()) }
                    Hairline()
                }
            }
        }
    }
}

private struct EvalTrend: View {
    @ObservedObject var store: EvalStore
    let detail: EvalDetail
    var body: some View {
        let version = detail.run.referenceVersion ?? 0
        Caption(
            name: "Latest reports under matching conditions", icon: "chart.xyaxis.line",
            count: detail.trend.count)
        Note(
            text:
                "Lower distance means closer agreement with the requested model’s reference. The chart plots scored results from up to 200 runs in this date range, excluding independent controls."
        )
        if detail.trend.contains(where: { $0.distance != nil }) {
            TrendChart(points: detail.trend)
        }
        Hairline()
        Text("Trusted matches · v\(version)").bold()
        Text(
            [evalCounts(detail.groups), "Unclassified × \(detail.unknown)"].filter { !$0.isEmpty }.joined(
                separator: "   ·   ")
        ).foregroundStyle(aqua)
        Note(
            text: (detail.mixed ? "Multiple matching groups observed. " : "")
                + "Counts reflect sampled behavior. They cannot establish the provider’s routing proportions."
        )
        ForEach(detail.trend) { p in
            HStack {
                if detail.run.readOnly {
                    // The numbers are those of the other library, and open nothing here.
                    Text(stamp(p.started))
                } else {
                    Button("#\(p.id) · \(stamp(p.started))") { store.open(p.id) }.buttonStyle(.plain).foregroundStyle(aqua)
                        .disabled(store.busy)
                }
                Text("\(p.valid) valid · \(number(p.latency)) ms").hintLabel()
                Text("v\(p.version)").hintLabel()
                Spacer()
                Text(p.status)
                Text(p.route.isEmpty ? "Unclassified" : p.route).frame(width: 160, alignment: .trailing)
                Text(evalDistance(p.distance)).frame(width: 62)
            }.lineLimit(1).monospacedDigit()
        }
    }
}

private struct TrendChart: View {
    let points: [EvalDetail.Point]
    private let palette = [aqua, mauve, peach, gold, danger, primaryInk]
    var body: some View {
        let versions = Set(points.compactMap { $0.distance == nil ? nil : $0.version }).sorted()
        let colors = versions.indices.map { palette[$0 % palette.count] }
        Chart(points) { point in
            if let distance = point.distance {
                PointMark(
                    x: .value("Time", Date(timeIntervalSince1970: Double(point.started) / 1000)),
                    y: .value("Distance", distance)
                )
                .foregroundStyle(by: .value("Library", "v\(point.version)"))
            }
        }
        .chartForegroundStyleScale(domain: versions.map { "v\($0)" }, range: colors)
        .chartLegend(.hidden)
        .chartXAxis {
            AxisMarks {
                AxisGridLine()
                AxisValueLabel().font(.system(size: 12)).foregroundStyle(primaryInk)
            }
        }
        .chartYAxis {
            AxisMarks {
                AxisGridLine()
                AxisValueLabel().font(.system(size: 12)).foregroundStyle(primaryInk)
            }
        }
        .frame(height: 142)
        reportScroll(.horizontal) {
            HStack(spacing: 16) {
                ForEach(versions.indices, id: \.self) { i in
                    HStack(spacing: 5) {
                        Circle().fill(colors[i]).frame(width: 8, height: 8)
                        Text("Library v\(versions[i])").font(.system(size: 12)).foregroundStyle(primaryInk)
                    }
                }
            }
        }
    }
}

private struct CalibrationPanel: View {
    @ObservedObject var store: EvalStore
    let detail: EvalDetail
    @State private var holdout = 0
    @State private var trusted = false
    @State private var expected = "?"
    @State private var confirm = false
    private var source: EvalRun { detail.run }
    private var refs: [EvalResult.Reference] {
        detail.reports.last?.result.references.filter(\.trusted) ?? []
    }
    private func rate(_ n: Int, _ d: Int) -> String {
        d == 0
            ? "—  (0 tested)"
            : (Double(n) / Double(d)).formatted(.percent.precision(.fractionLength(1))) + "  (\(n)/\(d))"
    }
    var body: some View {
        let v = detail.validation
        VStack(alignment: .leading, spacing: 13) {
            Caption(name: "New reference", icon: "square.stack.3d.up")
            if source.usable == 1 && source.pruned == 0 && v.expected == nil && !detail.holdouts.isEmpty {
                Note(
                    text:
                        "Use this run as training data. Select a separate, independent holdout from the same source. New versions never change previous reports."
                )
                Picker("Calibration holdout", selection: $holdout) {
                    Text("Select a run").tag(0)
                    ForEach(detail.holdouts) { h in Text("#\(h.id) · \(stamp(h.started))").tag(h.id) }
                }
                Toggle("I independently verified both runs and trust their source", isOn: $trusted)
                Button(trusted ? "Create trusted baseline" : "Create personal baseline") {
                    store.change("baseline", EvalRequest(id: source.id, holdout: holdout, trusted: trusted))
                }.buttonStyle(GlassCommand()).disabled(holdout == 0 || store.busy)
            } else {
                Note(
                    text:
                        "Calibration needs two complete, independent runs with the same model, entry, client, deck and settings. Labeled controls cannot be used."
                )
            }
            Note(text: "Each category has a distance limit based on variation in the training and holdout runs.")
            ForEach(
                store.index?.baselines.filter {
                    $0.scope == source.scope && $0.model == source.config.model
                } ?? []
            ) { b in
                Pair(
                    name:
                        "v\(b.id) · \(b.trusted == 1 ? "Trusted" : "Personal") · #\(b.source) + #\(b.holdout)",
                    value: b.limits)
            }
            Hairline()
            Caption(
                name: "Independent controls · v\(source.referenceVersion ?? 0)", icon: "checkmark.seal",
                count: v.total)
            Note(
                text:
                    "Labels use the original prediction. The same-source and other-source rates exclude unclassified and outside-library runs. Counts cover matching conditions and the same library version."
            )
            Pair(name: "False alerts · same source", value: rate(v.falseAlerts, v.same))
            Pair(name: "Missed changes · other source", value: rate(v.misses, v.other))
            Pair(name: "Unclassified · all controls", value: rate(v.unknown, v.total))
            if let matches = v.outsideMatches {
                Pair(name: "False matches · outside library", value: rate(matches, v.outside))
            } else {
                Pair(name: "Outside-library inputs", value: number(v.outside))
            }
            if let label = v.expected {
                Text("Locked source · " + (label.isEmpty ? "Outside library" : label)).foregroundStyle(aqua)
            } else if !v.training && refs.contains(where: { $0.model == source.config.model }) {
                HStack {
                    Picker("Known source", selection: $expected) {
                        Text("Select independently known model").tag("?")
                        Text("Outside library").tag("")
                        ForEach(refs) { ref in Text(ref.model).tag(ref.model) }
                    }
                    Button("Lock label…") { confirm = true }.disabled(expected == "?" || store.busy)
                }
            }
        }
        .alert("Reserve this run for independent validation?", isPresented: $confirm) {
            Button("Cancel", role: .cancel) {}
            Button("Lock label") { store.change("label", EvalRequest(id: source.id, expected: expected)) }
        } message: {
            Text(
                "This label is permanent. The run will be excluded from calibration and the routing trend.")
        }
    }
}
