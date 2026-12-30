import SwiftUI

extension EvalRun {
    // A public ranking says where the requested model came. The line below names the closest one.
    fileprivate var outcome: String {
        guard publicLeader != nil else { return status }
        return publicRank.map { "Request ranks #\($0)" } ?? "Closest known model"
    }
    fileprivate var tint: Color {
        if publicLeader != nil, let publicRank { return publicRank == 1 ? aqua : gold }
        return evalTint(status)
    }
}

// One color for each result, in the library and in its report.
func evalTint(_ status: String) -> Color {
    switch status {
    case "Consistent": aqua
    case "Possible drift": danger
    case "Retest needed", "Insufficient evidence": gold
    case "Running": mauve
    default: secondaryInk
    }
}

func evidenceName(_ key: String) -> String {
    switch key {
    case "numbers", "Numbers": return "Number sequences"
    case "tokenizer": return "Token counts"
    case "ability": return "Task accuracy"
    case "short": return "Short answers"
    case "Instruction": return "Following instructions"
    case "Context": return "Long context"
    case "Mock tool": return "Tool selection"
    case "JSON": return "JSON output"
    default:
        let fields = key.split(separator: "/", maxSplits: 1)
        guard fields.count == 2 else { return key }
        let subject = fields[1].lowercased()
        switch fields[0] {
        case "en": return "English · " + subject
        case "zh": return "Chinese · " + subject
        case "Tokens": return "Token count · " + String(fields[1])
        case "Numbers": return "Numbers · " + subject
        case "Dubias": return "Dubias · " + subject.replacingOccurrences(of: "query-0", with: "sequence ")
        default: return "Other question"
        }
    }
}

extension EvalIndex.Baseline {
    var limits: String {
        if needsRecalibration == 1 { return "Recalibrate with two new runs" }
        guard let thresholds else { return "Overall limit " + evalDistance(threshold) }
        return thresholds.keys.sorted().map {
            evidenceName($0) + " " + evalDistance(thresholds[$0])
        }.joined(separator: "   ·   ")
    }
}

struct EvaluationLibrary: View {
    @ObservedObject var store: EvalStore
    let index: EvalIndex
    @State private var selection = [EvalRun]()
    @State private var baselines = false
    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                TextField("Entry, origin, provider or model", text: $store.filter.search)
                    .textFieldStyle(.roundedBorder).frame(maxWidth: 305)
                Toggle("Dates", isOn: $store.filter.range)
                if store.filter.range {
                    DatePicker(
                        "From", selection: $store.filter.from, in: ...store.filter.through, displayedComponents: .date
                    ).labelsHidden()
                    Text("to").hintLabel()
                    DatePicker(
                        "Through", selection: $store.filter.through, in: store.filter.from...Date(),
                        displayedComponents: .date
                    ).labelsHidden()
                }
                Spacer()
                Button("Baselines (\(index.baselines.count + (index.sharedBaselines?.count ?? 0)))") { baselines.toggle() }.buttonStyle(
                    GlassCommand())
                Glyph(name: "arrow.clockwise", label: "Refresh library") { Task { await store.reload() } }
            }.bar(48)
                .task(id: store.filter) {
                    guard store.needsReload else { return }
                    do { try await Task.sleep(for: .milliseconds(220)) } catch { return }
                    guard store.needsReload else { return }
                    await store.reload()
                }
            if baselines {
                Note(
                    text:
                        "Distance limits come from independent calibration runs. A lower limit permits less variation in that category."
                )
                .frame(maxWidth: .infinity, alignment: .leading).padding(14)
                let known = index.baselines + (index.sharedBaselines ?? [])
                ForEach(known.indices, id: \.self) { i in
                    let b = known[i]
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            // The numbers are those of the computer that has the reference.
                            if let origin = b.origin { Text(origin.name).foregroundStyle(secondaryInk) }
                            Text("v\(b.id)").fontWeight(.medium)
                            ModelName(id: b.model).fontWeight(.medium)
                            Tag(title: b.trusted == 1 ? "Trusted" : "Personal", color: b.trusted == 1 ? aqua : mauve)
                            Spacer()
                            Text("Runs #\(b.source) + #\(b.holdout)")
                            Text(stamp(b.created)).hintLabel()
                        }
                        Text(b.limits).hintLabel()
                    }.bar(58)
                }
                Hairline()
            }
            if !selection.isEmpty {
                HStack {
                    Caption(name: "Compare runs", icon: "rectangle.split.2x1")
                    if selection.count == 2 {
                        Text(
                            selection[0].scope == selection[1].scope
                                ? "Same conditions" : "Different conditions · thresholds are separate"
                        ).foregroundStyle(gold)
                    } else {
                        Text("Select one more run").hintLabel()
                    }
                    Spacer()
                    Button("Clear") { selection = [] }.buttonStyle(GlassCommand())
                }.bar()
                HStack(spacing: 26) {
                    ForEach(selection, id: \.libraryID) { r in
                        VStack(alignment: .leading, spacing: 6) {
                            HStack {
                                Text("\(r.ownerLabel)\(r.runLabel)   \(agentName(r.config.entry))")
                                ModelName(id: r.config.model)
                            }.bold()
                            Note(
                                text:
                                    "\(r.config.route) · \(r.config.client)"
                            )
                            Note(
                                text:
                                    "\(r.config.tier) · \(r.config.context) · \(r.config.tools) · Temperature \(r.config.temperature?.formatted() ?? "default")"
                            )
                            Text(
                                "\(r.valid)/\(r.count) valid   ·   \(number(r.tokens))\(r.unknown > 0 ? "+" : "") tokens   ·   \(number(r.latency)) ms"
                            )
                            if r.config.usesPublicBank {
                                Text(r.publicLeader.map { "Top public match · " + $0 } ?? r.status).foregroundStyle(r.tint)
                            } else {
                                Text("\(r.status)   ·   Distance \(evalDistance(r.distance))").foregroundStyle(r.tint)
                            }
                        }.frame(maxWidth: .infinity, alignment: .leading)
                    }
                }.padding(18)
                Hairline()
            }
            if index.runs.isEmpty {
                Blank(
                    title: "No matching evaluations",
                    reason:
                        "Review a new test in Evaluate or import an isolated run. Passive observations stay in Observed.",
                    icon: "tray")
                Button("New evaluation") { store.tab = "Evaluate" }.prominentCommand().padding(
                    .bottom, 22)
            } else {
                HStack {
                    Text("Compare").frame(width: 62)
                    Text("Run / Entry").frame(maxWidth: .infinity, alignment: .leading)
                    Text("Started").frame(width: 182, alignment: .leading)
                    Text("Valid").frame(width: 76, alignment: .trailing)
                    Text("Tokens").frame(width: 80, alignment: .trailing)
                    Text("Result / Distance").frame(width: 174, alignment: .leading)
                        .help("Lower distance means closer agreement with the requested model’s reference.")
                }.hintLabel().padding(.horizontal, 18).frame(height: 32)
                ForEach(index.runs, id: \.libraryID) { r in
                    Hairline()
                    HStack {
                        let selected = selection.contains { $0.libraryID == r.libraryID }
                        Toggle(
                            "Compare \(r.ownerLabel)\(r.runLabel)",
                            isOn: Binding(
                                get: { selected },
                                set: { yes in
                                    if yes { selection.append(r) } else { selection.removeAll { $0.libraryID == r.libraryID } }
                                })
                        ).labelsHidden().frame(width: 62).disabled(
                            r.finished == nil || (!selected && selection.count == 2))
                        Button {
                            store.open(r)
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        Text(r.runLabel)
                                        ModelName(id: r.config.model)
                                    }.fontWeight(.semibold)
                                    Text("\(r.ownerLabel)\(agentName(r.config.entry)) · \(r.config.provider) · \(r.config.tier)").hintLabel()
                                }.frame(maxWidth: .infinity, alignment: .leading)
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(stamp(r.started))
                                    Text(r.readOnly ? "Shared result" : r.job == 0 ? "Imported" : "Job #\(r.job) · " + r.state).hintLabel()
                                }.frame(width: 182, alignment: .leading)
                                Text("\(r.valid)/\(r.count)").frame(width: 76, alignment: .trailing)
                                Text(compact(r.tokens) + (r.unknown > 0 ? "+" : "")).frame(
                                    width: 80, alignment: .trailing)
                                HStack {
                                    VStack(alignment: .leading, spacing: 4) {
                                        Text(r.outcome).foregroundStyle(r.tint).fontWeight(.medium)
                                        Text(r.pruned == 1 ? "Summary only" : (r.publicLeader ?? evalDistance(r.distance)))
                                            .hintLabel()
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right").foregroundStyle(secondaryInk)
                                }.frame(width: 174)
                            }.frame(height: 60).contentShape(Rectangle())
                        }.buttonStyle(.plain).disabled(store.busy || r.finished == nil)
                    }.monospacedDigit().lineLimit(1).padding(.horizontal, 18).modifier(HoverRow())
                }
            }
            HStack {
                Text("Kept \(index.days) days   ·   Lower distance means a closer match to the reference.")
                    .hintLabel()
                Spacer()
                Button("Previous") { turn(-100) }.disabled(store.offset == 0)
                Text("Page \(store.offset / 100 + 1)")
                Button("Next") { turn(100) }.disabled(index.runs.count < 100)
            }.buttonStyle(GlassCommand()).bar()
        }.onChange(of: index.days) { selection = [] }
            .onChange(of: store.sheet) { old, _ in if old == .management { selection = [] } }
    }
    private func turn(_ delta: Int) {
        store.offset += delta
        Task { await store.reload() }
    }
}

struct ManageLibrary: View {
    @ObservedObject var store: EvalStore
    @State private var days = 365
    @State private var action = ""
    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Caption(name: "Library storage", icon: "internaldrive")
            HStack {
                Text("Keep evaluations for")
                TextField("Days", value: $days, format: .number).frame(width: 86)
                Text("days")
                Spacer()
                Button("Apply…") { action = "retention" }.disabled(!(1...3650).contains(days))
            }
            Note(
                text:
                    "Shortening retention immediately deletes older runs, their reports and expired references. Their usage totals stay in History. Session history stays separate."
            )
            Hairline()
            HStack {
                Button("Clear library…", role: .destructive) { action = "all" }
                Spacer()
                Button("Done") { store.sheet = nil }.keyboardShortcut(.cancelAction)
            }
            EvalIssue(store: store)
        }.padding(24).frame(width: 490).onAppear { days = store.index?.days ?? 365 }
            .alert(
                action == "all"
                    ? "Delete local evaluations, baselines and their usage totals?"
                    : "Apply retention and remove expired records?",
                isPresented: Binding(get: { !action.isEmpty }, set: { if !$0 { action = "" } }),
                presenting: action
            ) { mode in
                Button("Cancel", role: .cancel) {}
                Button("Confirm", role: .destructive) {
                    store.change("clean", EvalRequest(confirm: true, mode: mode, days: days))
                }
            }
    }
}
