import SwiftUI

// The session selected on the Sessions page. Sheets have none.
struct SessionContext {
    let m: AppState
    let row: SessionRow
    let parent: SessionRow?
    // The session of the row with all its subagents, when it has any.
    var family: SessionGroup?

    var whole: SessionGroup? { family?.root.id == row.id ? family : nil }
}

struct Detail: View {
    let origin: Trace
    let live: Bool
    var session: SessionContext?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dashboardActive) private var dashboardActive
    @AppStorage("interval") private var interval = 3
    @AppStorage(ViewSelection.detailTab) private var mode = "Call tree"
    @State private var navigation: Trace?
    @State private var data: Inspector?
    @State private var report: Report?
    @State private var selection: EventName?
    @State private var summary = false
    @State private var expanded = Set<EventName>()
    @State private var problem: String?
    @State private var pinned = false
    @State private var visibleHeight: CGFloat = 0

    // What the calls on screen depend on.
    private struct Read: Equatable {
        let query: Trace
        let row: SessionRow?
        let revision: Int
    }
    private var read: Read {
        var query = current
        // A session of the list has its numbers of the range in its row, so moving edges alone change nothing.
        if session != nil && navigation == nil { (query.start, query.end) = (0, 0) }
        return Read(query: query, row: session?.row, revision: session?.m.revision ?? 0)
    }
    private var current: Trace {
        var t = navigation ?? origin
        // A refresh without news moves the edges of the list and draws nothing.
        if navigation == nil, let edges = session?.m.lastQuery?.edges, let first = edges.first, let last = edges.last {
            (t.start, t.end) = (first, last)
        }
        t.raw = mode == "Raw events"
        return t
    }
    private var scoped: Bool {
        current.start != 0 || current.end != 0 || !current.window.isEmpty
            || !current.content.isEmpty || !current.direction.isEmpty
    }
    private var follows: Bool {
        live && current.offset == 0 && current.anchor == .none && current.turn.isEmpty
    }

    // Stop following in the background, but never leave the first read unfinished.
    private var canFollow: Bool { live && (session?.row.canFollow ?? (data?.running == true)) }
    private var idle: Bool { (pinned && canFollow) || (follows && !dashboardActive && data != nil) }

    var body: some View {
        VStack(spacing: 0) {
            if let session {
                SessionHeader(session: session, report: report) { controls }.zIndex(1)
            } else { header }
            Hairline()
            // A session on its own page is covered by the line above the page.
            if session == nil { LostEvents(count: data?.lost) }
            if let problem { Text(problem).foregroundStyle(danger).padding(8) }
            if let session {
                ScrollView {
                    VStack(spacing: 0) {
                        SessionSummary(
                            m: session.m, row: session.row, family: session.family, report: $report,
                            available: visibleHeight, raw: current.raw)
                        if let data, data.stats != nil {
                            SessionCalls(
                                data: data, raw: current.raw, scoped: scoped, selection: summary ? nil : selection,
                                summary: summary, mode: modeSelection, pick: select, close: close, move: move,
                                turn: changeTurn, showAll: showAll)
                        } else {
                            placeholder.padding(.vertical, 40)
                        }
                    }
                }
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { visibleHeight = $0 }
                .onReceive(session.m.refreshed.$date.dropFirst()) { _ in
                    let unseen = follows && navigation == nil && outrunsRow(session.row)
                    if !idle && (problem != nil || unseen) { Task { await load() } }
                }
            } else if let data, data.stats != nil {
                HStack(spacing: 0) {
                    InspectorTree(
                        data: data, raw: current.raw, scoped: scoped, selection: summary ? nil : selection,
                        expanded: $expanded, pick: select, move: move, turn: changeTurn, showAll: showAll
                    ).frame(width: 268)
                    Hairline(vertical: true)
                    VStack(spacing: 0) {
                        ScrollView {
                            InspectorContent(
                                data: data, event: summary ? nil : data.event(selection), pick: select
                            ).padding(18).frame(maxWidth: .infinity, alignment: .leading)
                        }.id(summary ? nil : selection)
                        if !summary, data.terminal != nil {
                            Hairline()
                            Button { select(nil) } label: {
                                HStack(spacing: 9) {
                                    Text(data.title).foregroundStyle(aqua)
                                    if let n = data.terminal?.duration { Text(inspectorSeconds(n)) }
                                    if let n = data.terminal?.first_token_ms { Text("First token " + inspectorSeconds(n)) }
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                }.hintLabel().monospacedDigit().bar(36).contentShape(Rectangle())
                            }.buttonStyle(.plain)
                        }
                    }.frame(maxWidth: .infinity)
                }
            } else {
                placeholder.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }.font(.system(size: 13)).foregroundStyle(primaryInk)
            .frame(width: session == nil ? 924 : nil, height: session == nil ? 640 : nil)
            .background(session == nil ? pane.opacity(0.93) : .clear)
            .onChange(of: canFollow) { _, allowed in
                if !allowed { pinned = false }
            }
            .task(id: idle ? nil : read) {
                if !idle { await load() }
            }
    }

    // Whether calls can change while the row stays: the raw view also shows lines of the log that are
    // no events, and agy rewrites a step while it runs.
    private func outrunsRow(_ row: SessionRow) -> Bool {
        current.raw && current.app == "Codex" || current.app == "agy" && (row.state == "Working" || row.state == "Attention")
    }

    @ViewBuilder private var placeholder: some View {
        if data != nil || problem != nil {
            VStack {
                Blank(title: "No matching events", reason: "The selection may be outside this range or the index has changed.")
                Button("Show all") { navigation = origin.unfiltered() }
                    .buttonStyle(GlassCommand())
            }
        } else {
            ProgressView()
        }
    }

    // Switching views keeps the selected event in place.
    private var modeSelection: Binding<String> {
        Binding(
            get: { current.raw ? "Raw events" : "Call tree" },
            set: { value in
                guard value != mode else { return }
                let id = summary ? data?.terminal?.id : selection
                mode = value
                var next = current
                if let id, !id.isIndexed {
                    next.turn = data?.turn ?? ""
                    next.anchor = .none
                } else { next.anchor = id ?? .none }
                next.offset = 0
                navigation = next
                pinned = false
            })
    }

    @ViewBuilder private var controls: some View {
        if canFollow && (follows || pinned) {
            let help = pinned ? "Follow new calls again" : "Pause automatic scrolling to new calls"
            if session != nil {
                Button { pinned.toggle() } label: {
                    Image(systemName: pinned ? "play.fill" : "pause.circle.fill")
                        .font(.system(size: pinned ? 12 : 14)).frame(width: 22, height: 22).contentShape(Rectangle())
                }.buttonStyle(.plain).help(help).accessibilityLabel(help)
            } else {
                Button(pinned ? "Resume" : "Pause") { pinned.toggle() }.buttonStyle(GlassCommand()).help(help)
            }
        } else if canFollow && navigation != nil {
            if session != nil {
                Button("Latest") { reset(nil) }.buttonStyle(.plain).foregroundStyle(aqua)
            } else {
                Button("Latest") { reset(nil) }.buttonStyle(GlassCommand())
            }
        }
    }

    private var header: some View {
        HStack(spacing: 10) {
            SessionIcon(app: origin.app)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 7) {
                    Text(agentName(origin.app)).font(.headline)
                    let project = data?.events.first?.project ?? ""
                    if !project.isEmpty { Text("/  " + project).truncationMode(.middle) }
                }
                HStack {
                    Text(origin.thread).font(.system(size: 11.5, design: .monospaced))
                        .truncationMode(.middle).textSelection(.enabled).help(origin.thread)
                    if let ms = data?.stats?.first { Text(historyDate(Date(ms: ms))).fixedSize() }
                }.hintLabel()
            }.lineLimit(1)
            Spacer(minLength: 0)
            Segments(items: ["Call tree", "Raw events"], value: modeSelection)
            controls
            Button("Done") { dismiss() }.buttonStyle(GlassCommand()).keyboardShortcut(.cancelAction)
        }.padding(.horizontal, 16).frame(height: 65)
    }

    private func select(_ e: Event?) {
        summary = e == nil || e?.kind == "Turn"
        selection = e?.id
        guard let data, let e else { return }
        expanded.insert(data.root(e).id)
        if current.raw && !data.rows.contains(e.id) {
            var next = current
            next.anchor = e.id
            navigation = next
            pinned = false
        }
    }

    private func close() {
        summary = false
        selection = nil
    }

    private func reset(_ next: Trace?) {
        navigation = next
        data = nil
        pinned = false
        summary = false
        selection = nil
        expanded = []
    }
    private func showAll() {
        let open = session == nil ? nil : selection
        reset(origin.unfiltered(anchor: selection.flatMap { $0.isIndexed ? $0 : nil } ?? data?.terminal?.id ?? .none))
        selection = open
    }
    private func move(_ offset: Int) {
        var next = current
        next.anchor = .none
        next.turn = data?.turn ?? ""
        next.offset = offset
        reset(next)
    }
    private func changeTurn(_ anchor: EventName) {
        var next = current
        next.anchor = anchor
        next.turn = ""
        next.offset = 0
        reset(next)
    }
    private func load() async {
        let query = current
        while !Task.isCancelled {
            do {
                let result = try await Bridge.shared.fetch(Inspector.self, ["detail", jsonArg(query)])
                guard !Task.isCancelled else { return }
                problem = nil
                let keep = result.event(selection)
                let selected = keep ?? result.selected(query.anchor)
                if data?.turn != result.turn { summary = false }
                data = result
                if keep == nil && session != nil {
                    // The table opens a call only when asked. Keep an open turn summary.
                    selection = nil
                } else if keep == nil {
                    selection = selected?.id
                    summary = selected?.kind == "Turn"
                    expanded = selected.map { [result.root($0).id] } ?? []
                }
            } catch { if !Task.isCancelled { problem = error.localizedDescription } }
            if !follows || (session != nil && query.end != 0) { return }
            do { try await Task.sleep(for: .seconds(max(1, interval))) } catch { return }
        }
    }
}

struct EventCaptures: View {
    let localID: Int
    let kind: String
    @State private var flow: Flow?
    @State private var inspect = false
    @State private var showBody = false
    var body: some View {
        HStack {
            if kind != "Usage" {
                Button("Check saved body") { showBody = true }
            }
            if let flow {
                Button("Gateway · \(shortBytes(flow.sent+flow.received))") { inspect = true }
                    .sheet(isPresented: $inspect) { FlowDetail(f: flow) }
            }
        }.sheet(isPresented: $showBody) { PayloadReader(payload: Payload(id: localID, side: "Event")) }
            .task(id: localID) {
                flow = nil
                guard kind == "Usage" else { return }
                let result = try? await Bridge.traffic.hub(
                    FlowPage.self, "flows", JSONEncoder().encode(FlowFilter(event: localID)))
                if !Task.isCancelled { flow = result?.records.first }
            }
    }
}
