import SwiftUI

struct LinkSettings: View {
    @ObservedObject var host: HostConnection
    let visible, data: Bool
    @StateObject private var model: LinkModel
    @State private var dialog: LinkDialog?

    init(host: HostConnection, visible: Bool, data: Bool) {
        self.host = host
        self.data = data
        self.visible = visible
        _model = StateObject(wrappedValue: LinkModel { try await host.send($0, $1) } history: {
            try await Bridge.status.fetch(ComputersReply.self, ["computers"]).history
        })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Spacer()
                if model.busy { ProgressView().controlSize(.small) }
                Button("Refresh") {
                    model.problem = nil
                    model.message = nil
                    Task { await model.refresh() }
                }.buttonStyle(GlassCommand()).disabled(model.busy || host.lost)
            }
            if let status = model.status {
                Group {
                    if data { backups(status) } else { computers(status) }
                }.disabled(model.busy || host.state == nil)
                footer(status)
            } else if model.problem == nil && !host.lost {
                ProgressView("Loading settings…").controlSize(.small)
            }
            if let problem = model.problem ?? host.state?.connection?.problem {
                Text(problem).foregroundStyle(gold).fixedSize(horizontal: false, vertical: true)
            }
        }
        .task(id: visible && host.state != nil) {
            if visible && host.state != nil { await model.refresh() }
            else { dialog = nil }
        }
        .onChange(of: host.state?.connection) {
            if visible, let value = host.state?.connection { model.receive(value) }
        }
        .sheet(item: $dialog) { item in
            LinkSheet(model: model, dialog: item)
        }
    }

    private func open(_ next: LinkDialog) {
        model.problem = nil
        model.message = nil
        dialog = next
    }

    @ViewBuilder private func computers(_ status: LinkStatements) -> some View {
        let alone = status.peers.isEmpty
        SettingsBlock("Computers") {
            SettingsGroup {
                let own = model.history?.computers.first(where: \.here)
                if let name = status.name {
                    SettingsRow(name, ["Local", own?.text].compactMap(\.self).joined(separator: " · ")) {}
                }
                if let own { notices(own) }
                ForEach(status.peers) { peer in
                    Hairline()
                    linked(peer)
                }
                // A removed computer keeps its history here, and says so.
                ForEach(model.unpaired) { entry in
                    Hairline()
                    SettingsRow(entry.name, entry.text ?? "") {}
                    notices(entry)
                }
                Hairline()
                SettingsRow(
                    alone ? "Add your other computer" : "Add another computer",
                    alone ? "Open Settings › Computers on both devices. Use the same local network or Tailscale."
                        : "Use a code once, within 10 minutes.", anchor: "Add a computer"
                ) {
                    HStack {
                        Button(alone ? "Add a computer" : "Show a code") { open(.show) }
                            .buttonStyle(LinkButton(primary: alone))
                        Button("Enter a code") { open(.enter) }.buttonStyle(GlassCommand())
                    }.fixedSize()
                }
            }
        }
        SettingsBlock("What you share") {
            SettingsGroup {
                SharingChoice(enabled: Binding(
                    get: { status.sharesSteps },
                    set: { enabled in model.perform { try await model.changeSharing(enabled) } }
                )).padding(.vertical, 15)
            }
        }.settingAnchor("What you share")
    }

    @ViewBuilder private func notices(_ entry: HistoryStatus.Entry, peer: LinkStatements.Peer? = nil) -> some View {
        ForEach(entry.notices.indices, id: \.self) { i in
            let notice = entry.notices[i]
            HStack {
                Text(notice.text).font(.system(size: 12)).foregroundStyle(gold).fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
                // Another edition of the helper can offer what this app cannot do.
                if let action = notice.action, let act = handler(action.id, peer) {
                    Button(action.label, action: act).buttonStyle(GlassCommand()).fixedSize()
                }
            }.padding(.bottom, 10)
        }
    }

    private func handler(_ action: String, _ peer: LinkStatements.Peer?) -> (() -> Void)? {
        switch action {
        case "remove": peer.map { peer in { open(.remove(peer)) } }
        case "enter": { open(.enter) }
        case "add": { open(.show) }
        case "network": {
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork") {
                NSWorkspace.shared.open(url)
            }
        }
        default: nil
        }
    }

    private func detail(_ peer: LinkStatements.Peer) -> String {
        if let text = model.entry(of: peer)?.text { return text }
        if let problem = peer.problem { return problem + " Your saved history is still available." }
        if let transfer = peer.progress {
            return "Receiving \(shortBytes(transfer.received)) of \(shortBytes(transfer.total))."
        }
        guard let time = peer.received else { return "Waiting for the first transfer." }
        return "Last contact at " + syncTime(time, now: Date()) + "."
    }

    @ViewBuilder private func linked(_ peer: LinkStatements.Peer) -> some View {
        SettingsRow(peer.name, detail(peer)) {
            HStack {
                Button("Sync now") { model.perform("Sync requested.") { try await model.sync() } }
                Button("Remove…") { open(.remove(peer)) }
            }.buttonStyle(GlassCommand()).fixedSize()
        }
        if let entry = model.entry(of: peer) { notices(entry, peer: peer) }
        if let transfer = peer.progress, transfer.total > 0 {
            ProgressView(value: Double(transfer.received), total: Double(transfer.total)).tint(aqua)
            Note(text: "Its numbers join when the transfer finishes.").padding(.vertical, 5)
        }
        Hairline()
        LinkContacts(peer: peer, model: model)
    }

    private func footer(_ status: LinkStatements) -> some View {
        let offline = status.peers.first { $0.problem != nil }
        let warning = data ? !status.backup.available || status.backup.problem != nil : offline != nil
        let summary: String
        if data && status.backup.problem != nil { summary = "Check the backup location" }
        else if data && !status.backup.available { summary = "No local history" }
        else if data { summary = status.backup.times.isEmpty ? "No completed backup" : "Backup available" }
        else if let history = model.history { summary = history.summary }
        else if let offline, let issue = offline.problem { summary = "\(offline.name) · \(issue)" }
        else if let peer = status.peers.first(where: { $0.progress != nil }), let transfer = peer.progress {
            summary = "\(peer.name) · \(shortBytes(transfer.received)) of \(shortBytes(transfer.total))"
        } else { summary = status.peers.isEmpty ? "Local only" : "\(status.peers.count + 1) computers" }
        return HStack {
            Circle().fill(warning ? gold : aqua).frame(width: 7, height: 7)
            Text(model.message ?? summary).font(.system(size: 12)).foregroundStyle(warning ? gold : secondaryInk)
        }
    }

    @ViewBuilder private func backups(_ status: LinkStatements) -> some View {
        let backup = status.backup
        let dates = backup.times.sorted(by: >)
        SettingsBlock(backup.available ? "Daily backup" : "History") {
            SettingsGroup {
                if let problem = backup.problem {
                    Text(problem).foregroundStyle(gold).padding(.vertical, 10)
                    Hairline()
                }
                if !backup.available {
                    SettingsRow("No local history", "Choose a backup to restore local history. Your other computers can send newer changes after pairing.") {
                        Button("Take over a backup…") { choose(folder: false) }.buttonStyle(LinkButton(primary: true))
                    }
                } else {
                    SettingsRow("Backup location", backup.folder.isEmpty
                        ? "In the app’s data folder. If you lose that folder or disk, you lose this backup too."
                        : backup.folder) {
                        Button("Choose folder…") { choose(folder: true) }.buttonStyle(GlassCommand())
                    }
                    Hairline()
                    SettingsRow(dates.first.map { stamp($0) } ?? "No completed backup",
                                dates.isEmpty ? "" : "Most recent completed backup") {
                        HStack {
                            Button("Back up now") {
                                model.perform("Backup complete.") { try await model.backup(.init(action: "save")) }
                            }
                            if let time = dates.first {
                                Button("Go back to…") { open(.restore(time)) }
                            }
                        }.buttonStyle(GlassCommand())
                    }
                    if dates.count > 1 {
                        Hairline()
                        DisclosureGroup("Earlier backups") {
                            ForEach(dates.dropFirst(), id: \.self) { time in
                                SettingsRow(stamp(time), "") {
                                    Button("Go back to…") { open(.restore(time)) }
                                        .buttonStyle(GlassCommand())
                                }
                            }
                        }.padding(.vertical, 14)
                    }
                }
            }
        }.settingAnchor("Daily backup")
    }

    private func choose(folder: Bool) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = folder
        panel.canCreateDirectories = folder
        panel.canChooseFiles = !folder
        panel.message = folder ? "Choose a folder on another disk to keep a separate copy." : "Choose backup.sqlite3."
        panel.begin { result in
            guard result == .OK, let url = panel.url else { return }
            if folder {
                model.perform("Backup location updated.") {
                    try await model.backup(.init(action: "folder", path: url.path))
                }
            } else {
                open(.take(url))
            }
        }
    }
}

private struct LinkContacts: View {
    let peer: LinkStatements.Peer
    let model: LinkModel
    @State private var expanded = false
    @State private var log: [LinkContact]?
    @State private var issue: String?

    var body: some View {
        DisclosureGroup("Contact history", isExpanded: $expanded) {
            if expanded {
                VStack(alignment: .leading, spacing: 6) {
                    if let issue { Text(issue).foregroundStyle(gold) }
                    else if let log {
                        if log.isEmpty { Note(text: "No contacts yet.") }
                        ForEach(log.indices, id: \.self) { i in
                            let entry = log[i]
                            Note(text: "\(stamp(entry.ended)) · \(entry.note) Sent \(countLabel(entry.rowsOut, "record")) and received \(countLabel(entry.rowsIn, "record")).")
                        }
                    } else { Note(text: "Checking contact history…") }
                }
                .frame(maxWidth: .infinity, alignment: .leading).padding(.top, 6)
                .task(id: peer.received) {
                    issue = nil
                    do {
                        let entries = try await model.contacts(peer)
                        if !Task.isCancelled { log = entries }
                    } catch { if !Task.isCancelled { issue = error.localizedDescription } }
                }
            }
        }.padding(.vertical, 14)
    }
}

// Questions belong to the resident. Keep each one visible until its answer is accepted.
struct LinkQuestionBanner: View {
    let question: HostState.Connection.Question
    let send: @MainActor (String, [String: String]) async -> Void
    @State private var answering = false

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 3) {
                    Text(question.title).fontWeight(.semibold).foregroundStyle(gold)
                    if !question.detail.isEmpty { Note(text: question.detail) }
                }
                Spacer()
                ForEach(question.actions) { action in
                    Button(action.label) {
                        guard !answering else { return }
                        answering = true
                        Task {
                            await send("link-answer", ["id": question.id, "action": action.id])
                            answering = false
                        }
                    }.buttonStyle(GlassCommand()).disabled(answering)
                }
            }.padding(.horizontal, 16).padding(.vertical, 8)
            Hairline()
        }
    }
}
