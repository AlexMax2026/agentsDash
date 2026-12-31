import SwiftUI

struct SoftwareUpdate: View {
    let model: SoftwareUpdateModel
    @Environment(\.settingsHeight) private var height

    private var status: SoftwareUpdateStatus? { model.status }
    private var daily: Bool { status?.daily ?? true }
    private var checking: Bool { model.active == .check || model.active == .auto }
    private var pending: SoftwareUpdateStatus.Release? { checking ? nil : status?.pending }
    private var failed: Bool { status?.failed == true || model.issue != nil }

    var body: some View {
        SettingsBlock("Software Update") {
            SettingsGroup {
                HStack(spacing: 18) {
                    VStack(alignment: .leading, spacing: 3) {
                        title
                        details
                    }.frame(maxWidth: 540, alignment: .leading)
                    Spacer(minLength: 0)
                    controls.fixedSize()
                }
                .padding(.vertical, min(16, max(8, 0.0142 * height)))
                .frame(minHeight: min(72, max(56, 40 + 0.03 * height)))
                .settingAnchor("Software Update")
                Hairline()
                SettingsRow("Check for updates daily", daily
                    ? "New versions appear in the sidebar. Downloads are manual."
                    : "Automatic checks are off. You can still check manually.") {
                    Toggle("Check for updates daily", isOn: Binding(
                        get: { daily }, set: { run($0 ? .enable : .disable) }))
                        .labelsHidden().toggleStyle(.switch).controlSize(.small)
                        .disabled(status == nil)
                }
            }.disabled(model.active != nil || (status == nil && model.issue == nil))
        }
    }

    private var title: some View {
        let installed = status?.installed ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        return HStack(spacing: 6) {
            if pending != nil, let icon = NSApp?.applicationIconImage {
                Image(nsImage: icon).resizable().frame(width: 20, height: 20)
                    .accessibilityHidden(true)
            }
            Text("agentsDash " + (installed ?? ""))
            if let pending {
                Image(systemName: "arrow.right").font(.system(size: 11))
                Text(pending.version).foregroundStyle(aqua)
            }
            Text("· macOS " + SoftwareUpdateModel.edition.capitalized)
        }.fontWeight(.semibold)
    }

    @ViewBuilder private var details: some View {
        if checking {
            Note(text: "Checking for updates…")
        } else {
            if let issue = model.issue {
                Note(text: issue)
            } else if status?.failed == true {
                Note(text: "Couldn’t reach GitHub. Check your connection and try again.")
            }
            if let pending {
                HStack(alignment: .firstTextBaseline, spacing: 5) {
                    if !pending.notes.isEmpty { Note(text: pending.notes) }
                    if let url = pending.notesLink {
                        Link(destination: url) {
                            HStack(spacing: 3) {
                                Text("Release notes")
                                Image(systemName: "arrow.up.right").font(.system(size: 11))
                            }.font(.system(size: 12)).foregroundStyle(aqua)
                        }.fixedSize()
                    }
                }
            } else if let release = status?.release {
                Note(text: "Version \(release.version) ignored." + (daily ? " You’ll be notified about the next release." : ""))
            } else if !failed {
                Note(text: lastCheck)
            }
        }
    }

    private var lastCheck: String {
        guard let checked = status?.checkedAt else { return "No update checks yet." }
        let date = Date(timeIntervalSince1970: checked)
        if date.timeIntervalSinceNow > -60 { return "You’re up to date. Checked just now." }
        let when = date.formatted(date: .abbreviated, time: .shortened)
        return "Last checked \(when)."
    }

    private var controls: some View {
        HStack(spacing: 10) {
            if checking {
                ProgressView().controlSize(.small)
                Text("Checking…").foregroundStyle(secondaryInk)
            } else {
                if let pending {
                    Button("Ignore This Version") { run(.ignore) }.buttonStyle(.plain).foregroundStyle(secondaryInk)
                    if let url = pending.downloadLink {
                        Link(destination: url) {
                            Label("Download · " + byteLabel(Int(pending.size)), systemImage: "arrow.down")
                                .fontWeight(.medium).foregroundStyle(ink(0x151722, 0xFFFFFF))
                                .padding(.horizontal, 12).padding(.vertical, 5).background(aqua, in: Capsule())
                        }.buttonStyle(.plain)
                    }
                } else if status?.ignored == true {
                    Button("Show Update") { run(.restore) }.buttonStyle(GlassCommand())
                }
                if pending == nil || failed {
                    Button(failed ? "Try Again" : "Check Now") { run(.check) }.buttonStyle(GlassCommand())
                }
            }
        }
    }

    private func run(_ action: SoftwareUpdateModel.Action) {
        Task { await model.perform(action) }
    }
}
