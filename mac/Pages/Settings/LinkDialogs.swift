import SwiftUI

enum LinkDialog: Identifiable {
    case show, enter, remove(LinkStatements.Peer), restore(Int), take(URL)

    var id: String {
        switch self {
        case .show: "Add a computer"
        case .enter: "Enter a code"
        case .remove(let peer): "Remove \(peer.name)?"
        case .restore(let time): "Go back to \(stamp(time))?"
        case .take: "Take over a backup"
        }
    }
}

struct SharingChoice: View {
    @Binding var enabled: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            Note(text: "Paired computers share session titles, projects, activity, usage, costs, account details, limit readings, network totals, evaluation results and settings. Your log files and sign-in secrets stay here.")
            Toggle("Show the current step on paired computers. Prompts, replies and commands stay on the original computer.", isOn: $enabled)
                .toggleStyle(.checkbox).tint(aqua).fixedSize(horizontal: false, vertical: true)
            Note(text: "This choice applies to all your computers.")
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct LinkButton: ButtonStyle {
    let primary: Bool
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        let fill = enabled && primary
        configuration.label.fontWeight(.semibold)
            .foregroundStyle(fill ? ink(0x151722, 0xFFFFFF) : enabled ? primaryInk : secondaryInk)
            .padding(.horizontal, 12).padding(.vertical, 5)
            .background(fill ? aqua : highlight, in: Capsule())
            .overlay(Capsule().stroke(configuration.isPressed ? primaryInk : .clear))
    }
}

struct LinkSheet: View {
    @ObservedObject var model: LinkModel
    let dialog: LinkDialog
    @Environment(\.dismiss) private var dismiss
    @State private var input = ""
    @State private var discard = false
    // What was chosen here. Until then the current choice stands, also when another computer changes it.
    @State private var choice: Bool?
    @State private var invitation: PairingCode?
    @State private var generation = 0
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(dialog.id).font(.system(size: 18, weight: .semibold))
            content
            if let problem = model.problem { Text(problem).foregroundStyle(gold) }
            HStack {
                if model.busy { ProgressView().controlSize(.small) }
                Spacer()
                Button(invitation == nil ? "Cancel" : "Close") {
                    model.problem = nil
                    dismiss()
                }.buttonStyle(GlassCommand()).keyboardShortcut(.cancelAction)
                confirm
            }.padding(.top, 6)
        }
        .font(.system(size: 13)).foregroundStyle(primaryInk)
        .padding(22).frame(width: 484).background(pane)
        .disabled(model.busy).interactiveDismissDisabled()
        .onAppear { focused = true }
        .task(id: generation) {
            guard case .show = dialog else { return }
            do {
                let next = try await model.show()
                if !Task.isCancelled { invitation = next }
            } catch {
                if !Task.isCancelled { model.problem = "Could not create a code. Check your network and try again." }
            }
        }
        .onChange(of: model.status?.peers) { before, after in
            guard case .show = dialog, let before, let after,
                  let paired = after.first(where: { peer in
                      !before.contains { $0.id == peer.id && $0.paired == peer.paired }
                  }) else { return }
            model.message = "Paired with \(paired.name)."
            dismiss()
        }
        .onDisappear {
            input = ""
            invitation = nil
            guard case .show = dialog else { return }
            Task {
                do { try await model.cancel() }
                catch { model.problem = "Could not cancel the pairing code. It may still work until it expires." }
            }
        }
    }

    @ViewBuilder private var content: some View {
        switch dialog {
        case .show:
            if let invitation {
                TimelineView(.periodic(from: .now, by: 1)) { tick in
                    if let remaining = invitation.countdown(at: tick.date.ms) {
                        SharingChoice(enabled: Binding(
                            get: { live },
                            set: { enabled in
                                model.perform {
                                    try await model.changeSharing(enabled)
                                    choice = enabled
                                }
                            }))
                        Note(text: "Choose Enter a code on your other computer. This code works once.")
                        Text(verbatim: invitation.code.replacingOccurrences(of: "-", with: " "))
                            .font(.system(size: 15, design: .monospaced)).privacySensitive()
                            .textSelection(.enabled).padding(15).frame(maxWidth: .infinity)
                            .background(secondaryInk.opacity(0.055), in: RoundedRectangle(cornerRadius: 8))
                        Note(text: remaining).monospacedDigit()
                    } else {
                        Note(text: "Code expired. Make a new code to try again.")
                        newCode
                    }
                }
            } else if model.problem != nil { newCode }
            else { ProgressView().controlSize(.small) }
        case .enter:
            SharingChoice(enabled: Binding(get: { live }, set: { choice = $0 }))
            TextField("Enter 32 characters", text: $input).focused($focused)
                .font(.system(size: 15, design: .monospaced)).privacySensitive()
                .disableAutocorrection(true).accessibilityLabel("Pairing code")
                .onChange(of: input) { model.problem = nil }
            Note(text: PairingCode.issue(code) ?? "32 of 32 characters")
        case .remove:
            Note(text: "This disconnects it from all your computers. Its history stays here. It can only come back with a new code.")
            Toggle("Also delete its history here", isOn: $discard).toggleStyle(.checkbox)
        case .restore:
            Note(text: "Changes from this backup will reach all your computers. Only records still available in the backup can be restored.")
        case .take(let file):
            Text(file.path).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
            Note(text: "The saved history will become the local history.")
        }
    }

    private var newCode: some View {
        Button("New code") {
            model.problem = nil
            invitation = nil
            generation += 1
        }.buttonStyle(LinkButton(primary: true))
    }

    private var live: Bool { choice ?? model.status?.sharesSteps == true }
    private var code: String { PairingCode.clean(input) }

    @ViewBuilder private var confirm: some View {
        switch dialog {
        case .show: EmptyView()
        case .enter:
            submit("Connect", "Computer paired.") { try await model.connect(code, live: live) }
                .disabled(PairingCode.issue(code) != nil)
        case .remove(let peer):
            submit("Remove", discard ? "Removed. Local copy deleted." : "Removed. History kept.", warning: true) {
                try await model.remove(peer, discard: discard)
            }
        case .restore(let time):
            submit("Go back", "Restored available records.", warning: true) {
                try await model.backup(.init(action: "restore", time: time))
            }
        case .take(let file):
            submit("Take over", "Backup taken over.") { try await model.backup(.init(action: "take", path: file.path)) }
        }
    }

    private func submit(_ label: String, _ message: String, warning: Bool = false,
                        _ action: @escaping @MainActor () async throws -> Void) -> some View {
        Button {
            model.perform(message) {
                try await action()
                dismiss()
            }
        } label: {
            if warning { Text(label).foregroundStyle(gold) } else { Text(label) }
        }.buttonStyle(LinkButton(primary: !warning))
    }
}
