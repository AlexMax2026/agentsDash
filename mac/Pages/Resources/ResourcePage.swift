import SwiftUI

struct ResourceAlertBadge: View {
    @ObservedObject var notices: ResourceNotices

    var body: some View {
        if !notices.alerts.isEmpty {
            Circle().fill(gold).frame(width: 7, height: 7).offset(x: 4, y: -3)
                .accessibilityLabel(notices.alerts.joined(separator: ", "))
        }
    }
}

struct ResourceFooter: View {
    @ObservedObject var store: ResourceStore

    var body: some View {
        if store.busy {
            Text("Checking resources…").hintLabel()
        } else if let scanned = store.scanned {
            UpdatedButton(time: scanned * 1000, label: "Scanned") { store.scan() }.fixedSize()
        } else {
            Text("Local resources").hintLabel()
        }
    }
}

struct ResourceToolbar: View {
    @ObservedObject var store: ResourceStore

    var body: some View {
        HStack(spacing: 9) {
            Segments(
                items: ResourceTab.allCases.map(\.rawValue),
                value: Binding(
                    get: { store.tab.rawValue },
                    set: { if let tab = ResourceTab(rawValue: $0) { store.open(tab) } }),
                title: { name in
                    let alerts = store.snapshot?.status.alerts.count ?? 0
                    return name == ResourceTab.automation.rawValue && alerts > 0 ? "\(name) · \(alerts)" : name
                }
            ).disabled(store.busy)
            Spacer(minLength: 0)
            Button { store.showHistory() } label: {
                Label("History", systemImage: "clock")
            }.buttonStyle(GlassCommand()).disabled(store.busy || store.snapshot == nil)
            Button { store.scan() } label: {
                if store.busy {
                    HStack(spacing: 5) {
                        ProgressView().controlSize(.small)
                        Text("Scanning…")
                    }
                } else {
                    Label("Scan now", systemImage: "arrow.clockwise")
                }
            }.buttonStyle(GlassCommand()).disabled(store.busy)
                .help(store.scanned.map { "Scanned " + stamp($0 * 1000) } ?? "Scan now")
        }
    }
}

struct ResourcePage: View {
    @ObservedObject var store: ResourceStore

    var body: some View {
        VStack(spacing: 0) {
            if let issue = store.issue {
                HStack {
                    Image(systemName: "exclamationmark.triangle").foregroundStyle(danger)
                    Text(issue).lineLimit(2).help(issue).textSelection(.enabled)
                    Spacer()
                    Glyph(name: "xmark", label: "Dismiss") { store.issue = nil }
                }.font(.system(size: 12)).padding(.horizontal, 16).padding(.vertical, 6)
                Hairline()
            }
            if let snapshot = store.snapshot {
                if let message = store.message, !message.isEmpty || !store.warnings.isEmpty {
                    HStack {
                        Text(message).lineLimit(1).help(message)
                        Spacer()
                        if !store.warnings.isEmpty {
                            Button { store.sheet = .warnings } label: {
                                Label(countLabel(store.warnings.count, "warning"), systemImage: "exclamationmark.triangle")
                            }.foregroundStyle(gold).buttonStyle(.plain)
                        }
                    }.font(.system(size: 12)).bar(31)
                    Hairline()
                }
                switch store.tab {
                case .processes: ResourceProcesses(store: store, snapshot: snapshot)
                case .storage:
                    if let inventory = store.inventory {
                        ResourceStorage(store: store, inventory: inventory, snapshot: snapshot)
                    } else {
                        waiting("storage")
                    }
                case .ports: ResourcePorts(store: store, snapshot: snapshot)
                case .automation: ResourceAutomation(store: store, snapshot: snapshot)
                }
            } else {
                waiting("resources")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .sheet(item: $store.sheet) { item in
            if let snapshot = store.snapshot {
                ResourceDialog(store: store, item: item, snapshot: snapshot)
            }
        }
    }

    private func waiting(_ name: String) -> some View {
        Blank(
            title: store.busy ? "Checking \(name)…" : "No \(name) scan available",
            reason: store.busy ? "Reading local data." : "Choose Scan now to retry.",
            icon: "magnifyingglass"
        ).frame(maxHeight: .infinity)
    }
}

private struct ResourceDialog: View {
    @ObservedObject var store: ResourceStore
    let item: ResourceSheet
    let snapshot: ResourceSnapshot

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(item.id).font(.title3.bold())
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    switch item {
                    case .review(let review):
                        Text(review.explanation)
                        Note(text: "Each item is rechecked before cleanup.")
                        rows(review)
                    case .preview:
                        let preview = ResourceReview(.clean, visible: snapshot.rows, selected: Set(snapshot.eligible))
                        Note(text: "Based on this scan and your current rules. Previewing does not close anything.")
                        if preview.rows.isEmpty { Text("No groups are eligible.") } else { rows(preview) }
                    case .history:
                        if snapshot.history.isEmpty { Text("No cleanup history yet.") }
                        ForEach(snapshot.history.indices, id: \.self) { index in
                            let event = snapshot.history[index]
                            HStack {
                                Text(event.title).bold()
                                Spacer()
                                Text(stamp(event.time * 1000)).hintLabel()
                            }
                            Note(text: event.detail).textSelection(.enabled)
                            Hairline()
                        }
                    case .warnings:
                        ForEach(store.warnings.indices, id: \.self) { index in
                            Text(store.warnings[index]).textSelection(.enabled)
                            Hairline()
                        }
                    case .simulators: ResourceSimulators(store: store, snapshot: snapshot, initial: "devices")
                    case .runtimes: ResourceSimulators(store: store, snapshot: snapshot, initial: "runtimes")
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }.frame(maxHeight: 350)
            HStack {
                Spacer()
                if case .review(let review) = item {
                    Button("Cancel", role: .cancel) { store.sheet = nil }.keyboardShortcut(.cancelAction)
                    Button(review.verb + " now", role: .destructive) { store.confirm(review) }
                        .buttonStyle(GlassCommand(fill: attention)).disabled(store.busy || review.rows.isEmpty)
                } else {
                    Button("Done") { store.sheet = nil }.keyboardShortcut(.defaultAction)
                }
            }
        }.padding(20).frame(width: 540).foregroundStyle(primaryInk)
    }

    private func rows(_ review: ResourceReview) -> some View {
        VStack(alignment: .leading, spacing: 9) {
            ForEach(review.rows) { row in
                Hairline()
                Pair(name: row.name, value: resourceSize(row.mb))
                Text(row.detail).hintLabel().textSelection(.enabled)
            }
            Hairline()
            Pair(name: review.action == .cleanStorage ? "Logical size" : "Memory", value: resourceSize(review.mb))
        }
    }
}
