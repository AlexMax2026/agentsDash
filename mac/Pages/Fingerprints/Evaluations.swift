import SwiftUI

struct FingerprintActions: View {
    @ObservedObject var store: EvalStore
    var body: some View {
        HStack(spacing: 9) {
            Segments(items: ["Observed", "Evaluate", "Library"], value: $store.tab)
            if store.busy { ProgressView().controlSize(.small) }
        }
    }
}

struct LibraryActions: View {
    @ObservedObject var store: EvalStore

    var body: some View {
        HStack(spacing: 8) {
            Caption(name: "Runs", icon: "clock.arrow.circlepath")
            Spacer()
            Button {
                store.loadFile()
            } label: {
                Label("Import run", systemImage: "square.and.arrow.down")
            }.buttonStyle(GlassCommand()).disabled(store.busy)
            Glyph(name: "gearshape", label: "Library retention and cleanup") {
                store.sheet = .management
            }
            .disabled(store.index == nil)
        }.bar()
    }
}

struct Fingerprints: View {
    @ObservedObject var m: AppState
    @ObservedObject var store: EvalStore
    @State private var cancelling: EvalIndex.Job?
    @Environment(\.dashboardActive) private var dashboardActive
    private var poll: EvalPoll? { dashboardActive ? store.index.flatMap { EvalPoll($0.jobs) } : nil }
    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(spacing: 0) { content }
            }
        }
        .task(id: dashboardActive) {
            guard dashboardActive else { return }
            await store.reload()
        }
        .task(id: poll) {
            guard let poll else { return }
            while !Task.isCancelled {
                do { try await Task.sleep(for: .milliseconds(poll.delay(now: Date().ms))) } catch { return }
                await store.pollJobs()
            }
        }
        .alert(
            "Cancel this evaluation job?",
            isPresented: Binding(get: { cancelling != nil }, set: { if !$0 { cancelling = nil } }),
            presenting: cancelling
        ) { job in
            Button("Keep job", role: .cancel) {}
            Button("Cancel job", role: .destructive) { store.schedule("cancel", job: job.id) }
        } message: { job in
            Text(
                "Job #\(job.id) for \(job.config.model) cannot resume after cancellation. All remaining rounds will stop. The provider may still charge for a request already sent."
            )
        }
        .sheet(
            item: $store.sheet,
            onDismiss: {
                store.issue = ""
                store.previews = []
                store.detail = nil
            }
        ) { sheet in
            Group {
                switch sheet {
                case .review:
                    if let preview = store.previews.first { ReviewEvaluation(store: store, preview: preview) }
                case .report:
                    if let detail = store.detail { EvaluationReport(store: store, detail: detail).id(detail.run.id) }
                case .management: ManageLibrary(store: store)
                }
            }.interactiveDismissDisabled(store.busy).foregroundStyle(primaryInk).background(pane)
        }
    }
    @ViewBuilder private var content: some View {
        if store.sheet == nil { EvalIssue(store: store) }
        if let index = store.index, !index.jobs.isEmpty {
            let terminal = index.jobs.filter(\.isTerminal)
            ForEach(index.jobs.filter { !$0.isTerminal } + terminal.prefix(2)) { job in
                jobRow(job)
            }
            if terminal.count > 2 {
                DisclosureGroup("Earlier stopped or interrupted jobs (\(terminal.count - 2))") {
                    ForEach(terminal.dropFirst(2)) { job in jobRow(job) }
                }.padding(.horizontal, 18).padding(.vertical, 8)
            }
        }
        switch store.tab {
        case "Evaluate": EvaluationForm(m: m, store: store)
        case "Library":
            LibraryActions(store: store)
            if let index = store.index {
                EvaluationLibrary(store: store, index: index)
            } else if store.issue.isEmpty {
                ProgressView().padding()
            }
        default:
            if let report = m.currentReport {
                PassiveEvidence(m: m, report: report)
            } else if let issue = m.readIssue {
                UnreadIndex(reason: issue)
            } else {
                ProgressView("Reading the local index…").padding()
            }
        }
    }
    @ViewBuilder private func jobRow(_ job: EvalIndex.Job) -> some View {
        EvaluationJob(store: store, job: job) { cancelling = job }
        Hairline()
    }
}

private struct EvaluationJob: View {
    @ObservedObject var store: EvalStore
    let job: EvalIndex.Job
    let requestCancellation: () -> Void
    var body: some View {
        HStack(spacing: 12) {
            Tag(title: job.state, color: job.state == "Active" ? aqua : gold)
            Text("Job #\(job.id)").lineLimit(1).fontWeight(.medium)
            ModelName(id: job.config.model).fontWeight(.medium)
            if job.isTerminal || job.state == "Cancelling" {
                VStack(alignment: .leading, spacing: 3) {
                    if let reason = job.reason, !reason.isEmpty, reason != job.state {
                        Text(job.config.advice(for: reason)).fontWeight(.medium)
                    }
                    Text(job.config.signedIn ? "Calls already sent count toward your account."
                        : "The provider may charge for requests already sent.").hintLabel()
                }
                Spacer()
            } else {
                if job.run != nil {
                    ProgressView(value: Double(job.checked), total: Double(job.planned)).tint(aqua).frame(width: 85)
                    Text("\(job.checked)/\(job.planned) started").monospacedDigit()
                } else {
                    TimelineView(.explicit([Date(ms: job.next)])) { _ in
                        Text(job.next <= Date().ms ? "Queued" : "Due \(stamp(job.next))")
                    }
                }
                Text("\(countLabel(job.remaining, "round")) left").hintLabel()
                Spacer()
                let paused = job.state == "Paused"
                Button(paused ? "Resume" : "Pause") {
                    store.schedule(paused ? "resume" : "pause", job: job.id)
                }
                Button("Cancel…", role: .destructive, action: requestCancellation)
            }
        }.buttonStyle(GlassCommand()).bar(job.isTerminal ? 54 : 44).disabled(store.busy)
    }
}

extension EvalConfig {
    fileprivate func advice(for reason: String) -> String {
        switch reason {
        case "Configuration changed" where signedIn: "\(entry) was updated during the test. Start it again in Evaluate."
        case "Configuration changed": "Configuration changed. Review a new job in Evaluate."
        case "Not signed in": "\(entry) is not signed in. Sign in there, then start the test again."
        case "Model unavailable": "Your account cannot use this model in \(entry)."
        case "Usage limit reached": "Your \(entry) usage limit is reached. Try again after it resets."
        case "Service unavailable": "The service is busy or unreachable. Try again later."
        case "Client not found": "\(entry) is no longer installed."
        case "Client version unsupported": "\(entry) \(client) rejected the test settings. Update it and try again."
        case "Client failed": "\(entry) stopped without a usable reply. Check that it works in a terminal."
        case "Isolation failed": "\(entry) used tools or extra steps, so the reply was discarded."
        default: reason
        }
    }
}

struct EvalIssue: View {
    @ObservedObject var store: EvalStore
    var body: some View {
        if !store.issue.isEmpty {
            HStack {
                Label(store.issue, systemImage: "exclamationmark.triangle").foregroundStyle(danger)
                Spacer()
                Glyph(name: "xmark", label: "Dismiss") { store.issue = "" }
            }.padding(.horizontal, 18).padding(.vertical, 9)
        }
    }
}

private struct EvaluationForm: View {
    @ObservedObject var m: AppState
    @ObservedObject var store: EvalStore
    private var direct: Bool { store.form.entry == "Direct API" }
    private var live: Bool { direct || store.form.signedIn }
    private var dev: Bool { m.hub?.config.dev == true }
    private var continuous: Binding<Bool> {
        Binding(
            get: { store.form.rounds > 1 },
            set: { enabled in
                store.form.rounds = enabled ? 7 : 1
                store.form.interval = enabled ? 1440 : 0
            })
    }
    private var methodNote: String {
        switch store.form.tier {
        case "Dubias":
            let bank = store.index?.dubiasModels.map { "\($0) public models" } ?? "the public bank"
            return "Three number sequences are scored locally against \(bank). No personal baseline needed. A close match cannot confirm identity."
        case "Quick":
            return "Four number sequences measure changes in number choices. Calibrate with two independent runs in Library."
        case "Standard":
            return "Quick plus six token counts and seven tasks run twice, including code, JSON and long context. Vision adds two calls."
        default:
            return "Standard plus eight English and Chinese prompts. A two-sample permutation test compares valid one-token answers with a calibrated Deep reference."
        }
    }
    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Caption(
                    name: store.parent.map { "Retest run #\($0)" } ?? "New evaluation", icon: "testtube.2")
                Spacer()
                if store.parent != nil {
                    Button("Detach retest") { store.parent = nil }.buttonStyle(GlassCommand())
                }
                Tag(title: "No project or session data")
            }.bar()
            HStack(spacing: 12) {
                ForEach(EvalMethod.all.filter { !store.form.signedIn || !$0.needsDirect }, id: \.name) { row in
                    let active = store.form.tier == row.name
                    Button {
                        if !active { store.choose(tier: row.name) }
                    } label: {
                        VStack(alignment: .leading, spacing: 8) {
                            HStack {
                                Label(row.name, systemImage: row.icon).font(.headline)
                                Spacer()
                                Text(row.calls + " calls").hintLabel()
                                Image(systemName: active ? "checkmark.circle.fill" : "circle")
                            }.foregroundStyle(active ? aqua : primaryInk)
                            Note(text: row.summary).multilineTextAlignment(.leading)
                        }.padding(13).frame(maxWidth: .infinity, minHeight: 84, alignment: .topLeading)
                            .background(
                                (active ? aqua : secondaryInk).opacity(active ? 0.09 : 0.045),
                                in: RoundedRectangle(cornerRadius: 12)
                            )
                            .overlay(RoundedRectangle(cornerRadius: 12).stroke(active ? aqua : line))
                    }.buttonStyle(.plain)
                        .accessibilityAddTraits(active ? .isSelected : [])
                        .disabled(store.parent != nil)
                }
            }.padding(.horizontal, 18).padding(.top, 16)
            Note(text: methodNote)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 18).padding(.vertical, 12)
            Hairline()
            HStack(alignment: .top, spacing: 0) {
                VStack(alignment: .leading, spacing: 13) {
                    Caption(name: "Target & conditions", icon: "scope")
                    if store.form.signedIn {
                        SignedInTarget(m: m, store: store)
                    } else {
                        target
                    }
                    if !live {
                        Note(
                            text:
                                "This client keeps its own tools and instructions, so the app cannot run a clean test through it. Export the fixed deck, collect it in isolated sessions and import the completed JSON."
                        )
                    }
                }.padding(18).frame(maxWidth: .infinity, alignment: .leading)
                Hairline(vertical: true)
                VStack(alignment: .leading, spacing: 13) {
                    Caption(name: "Limits per round", icon: "gauge.with.dots.needle.50percent")
                    limits
                }.disabled(!live).padding(18).frame(maxWidth: .infinity, alignment: .leading)
            }
            Hairline()
            HStack(spacing: 12) {
                Toggle("Continuous", isOn: continuous).toggleStyle(.switch).controlSize(.small).disabled(
                    !live)
                if continuous.wrappedValue {
                    Text("Every")
                    TextField("Minutes", value: $store.form.interval, format: .number).frame(width: 75)
                    Text("minutes  ×")
                    Stepper("\(store.form.rounds) rounds", value: $store.form.rounds, in: 2...365).fixedSize()
                } else {
                    Text("One round after confirmation").hintLabel()
                }
                Spacer()
                if !store.form.signedIn {
                    Button("Export deck") { store.save() }.buttonStyle(GlassCommand()).disabled(store.busy)
                }
                Button(reviewTitle) { store.review() }.prominentCommand()
                    .disabled(!store.canReview || store.busy)
            }.bar(56)
        }.task { await store.loadClients(m) }
    }
    private var reviewTitle: String {
        guard store.form.signedIn else { return "Review budget…" }
        return store.picked.isEmpty ? "Choose a model" : "Review \(countLabel(store.picked.count, "test"))…"
    }
    private var target: some View {
        Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 10) {
            GridRow {
                Text("Entry").hintLabel()
                HStack {
                    EntryPicker(store: store)
                    Picker("Protocol", selection: $store.form.apiProtocol) {
                        ForEach(["Chat", "Responses", "Messages", "Gemini"], id: \.self) { Text($0) }
                    }.labelsHidden()
                }
            }
            GridRow {
                Text("Provider").hintLabel()
                TextField("Provider name", text: $store.form.provider)
            }
            GridRow {
                Text("Origin").hintLabel()
                TextField("https://api.example.com", text: $store.form.origin)
            }
            GridRow {
                Text("Model ID").hintLabel()
                TextField("Exact requested model", text: $store.form.model)
            }
            if !direct {
                GridRow {
                    Text("Client version").hintLabel()
                    TextField("Version", text: $store.form.client)
                }
                GridRow {
                    Text("Context").hintLabel()
                    TextField("Context label", text: $store.form.context)
                }
                GridRow {
                    Text("Tools").hintLabel()
                    TextField("Tool configuration label", text: $store.form.tools)
                }
            }
            GridRow {
                Text("Temperature").hintLabel()
                TextField("Provider default", value: $store.form.temperature, format: .number)
            }
            if store.form.allowsVision {
                GridRow {
                    Text("Vision").hintLabel()
                    Toggle("Include two fixed image probes", isOn: $store.form.image)
                }
            }
            if store.form.tier == "Deep" {
                GridRow {
                    Text("Sampling").hintLabel()
                    Stepper(
                        "\(store.form.repeats) repeats × 8 prompts", value: $store.form.repeats, in: 25...58)
                }
            }
        }.disabled(store.parent != nil)
    }
    @ViewBuilder private var limits: some View {
        Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 10) {
            GridRow {
                Text("Requests").hintLabel()
                TextField("Calls", value: $store.form.requests, format: .number)
                Text("Tokens").hintLabel()
                TextField("Tokens", value: $store.form.tokens, format: .number)
            }
            GridRow {
                Text("Timeout").hintLabel()
                TextField("Seconds", value: $store.form.timeout, format: .number).disabled(store.parent != nil)
                Text("seconds per request").hintLabel().gridCellColumns(2)
            }
            if !store.form.signedIn {
                GridRow {
                    Text("USD / 1M").hintLabel()
                    TextField("Input price", value: $store.form.inputPrice, format: .number)
                    TextField("Output price", value: $store.form.outputPrice, format: .number).gridCellColumns(
                        2)
                }
                GridRow {
                    Text("USD limit").hintLabel()
                    TextField("Optional with both prices", value: $store.form.usd, format: .number)
                        .gridCellColumns(3)
                }
            }
        }
        Toggle("Keep sanitized answers in Dev mode", isOn: $store.form.details).disabled(!dev)
        if store.form.signedIn {
            Note(
                text:
                    "Each call starts in an empty temporary folder, without tools, project files or saved history. Calls count toward your plan’s limits, or are billed if the client uses an API key. The app never reads the sign-in."
            )
        }
        Note(
            text:
                "One request at a time. No retries. Missing usage reserves the full estimate. Only answers from the fixed deck are eligible for storage."
        )
    }
}

private struct ReviewEvaluation: View {
    @ObservedObject var store: EvalStore
    // All tests in one review share every setting except the model; preview holds the first.
    @Environment(\.dashboardHeight) private var windowHeight
    let preview: EvalPreview
    @State private var key = ""
    @State private var accept = false
    private var fits: Bool { store.previews.allSatisfy(\.fits) }
    var body: some View {
        let p = preview
        let c = p.config
        let count = store.previews.count
        VStack(alignment: .leading, spacing: 13) {
            HStack {
                Caption(name: "Review evaluation", icon: "checkmark.shield")
                Spacer()
                Tag(title: c.tier + " · Fixed questions")
            }
            ScrollView {
                VStack(alignment: .leading, spacing: windowHeight < 700 ? 8 : 13) {
                    Text(count == 1 ? c.provider + "   /   " + c.model : "\(count) models, one after another")
                        .font(.title2.bold())
                    Text(p.target).font(.body.monospaced()).textSelection(.enabled).foregroundStyle(aqua)
                    Hairline()
                    if count > 1 { models }
                    Pair(
                        name: count > 1 ? "Per model" : "Per round",
                        value:
                            "\(number(p.requests)) requests   ·   \(number(p.tokens)) tokens"
                            + (c.signedIn ? "" : "   ·   \(evalMoney(p.price))")
                    )
                    Pair(name: "Token estimate", value: "\(number(p.input)) in   ·   \(number(p.output)) out")
                    if c.rounds > 1 {
                        Pair(name: "Schedule", value: "\(c.rounds) rounds, \(c.interval) min after each finishes")
                        Pair(
                            name: "All rounds",
                            value:
                                "\(number(p.scheduledRequests)) calls   ·   \(number(p.scheduledTokens)) tokens"
                                + (c.signedIn ? "" : "   ·   \(evalMoney(p.scheduledPrice))")
                        )
                        Note(text: "This job continues after closing the window. Quitting the app stops it after the current request, and it resumes the next time monitoring starts. Pause or cancel it in Library.")
                    }
                    Note(
                        text:
                            "The input reserve uses prompt bytes plus overhead. Output uses the requested maximum. A provider can bill differently or exceed the estimate on an in-flight request."
                    )
                    if count > 1 {
                        Pair(
                            name: "All models, one round",
                            value:
                                "\(number(store.previews.map(\.requests).reduce(0, +))) requests   ·   \(number(store.previews.map(\.tokens).reduce(0, +))) tokens"
                        )
                    }
                    if c.usesPublicBank {
                        if count == 1, let covered = p.dubiasIncludesModel {
                            Label(
                                covered ? "The public bank includes this model ID."
                                    : "No exact ID in the public bank. Only other models can be ranked.",
                                systemImage: covered ? "checkmark.circle" : "exclamationmark.triangle"
                            ).foregroundStyle(covered ? aqua : gold)
                        }
                        Note(text: "Dubias scores three fixed prompts locally. The ordered numbers are encrypted until the round ends. Only Dev recording with consent keeps a copy afterward.")
                    } else if c.tier == "Deep" {
                        Note(text: "The short-answer test uses this round’s samples and an independent Deep baseline. It adds no calls.")
                    }
                    if !fits {
                        Label(
                            "Over budget. Adjust the limits or choose fewer questions.",
                            systemImage: "exclamationmark.triangle"
                        ).foregroundStyle(danger)
                    } else {
                        if c.origin.hasPrefix("https://") {
                            SecureField("API key for this origin only", text: $key)
                            Note(
                                text:
                                    "The key stays encrypted locally while the job is active or paused. It is cleared from the job on completion or cancellation."
                            )
                        }
                        if p.price == nil {
                            Toggle(
                                c.signedIn
                                    ? "Use my \(c.entry) account for these calls. Usage limits or charges apply."
                                    : "I understand that pricing is unknown and charges may apply.",
                                isOn: $accept)
                        }
                    }
                    EvalIssue(store: store)
                }.padding(.trailing, 8).padding(.vertical, 4)
            }
            HStack {
                Button("Back") { store.sheet = nil }.keyboardShortcut(.cancelAction)
                Spacer()
                Button(
                    c.rounds > 1 ? "Start schedule" : count == 1 ? "Start evaluation" : "Start \(count) evaluations"
                ) {
                    store.submit(key: key, unknownPrice: accept)
                    key = ""
                }.prominentCommand()
                    .disabled(
                        !fits || (p.price == nil && !accept)
                            || (c.origin.hasPrefix("https://") && key.isEmpty))
            }.disabled(store.busy)
        }.padding(24).frame(width: 600, height: min(690, windowHeight - 100))
    }
    private var models: some View {
        LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], alignment: .leading, spacing: 8) {
            ForEach(store.previews, id: \.ticket) { row in
                HStack(spacing: 8) {
                    ModelName(id: row.config.model)
                    if row.dubiasIncludesModel == false { Text("Not in bank").hintLabel() }
                }
            }
        }
    }
}
