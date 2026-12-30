import AppKit
import SwiftUI

struct CapturePanel: View {
    @ObservedObject var m: AppState
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dashboardHeight) private var windowHeight
    @State private var draft: HubConfig?
    @State private var confirm = false
    @State private var working = false
    @State private var copied = ""
    @State private var inspect: Payload?
    @State private var storage: GatewayStorage?
    var body: some View {
        VStack(alignment: .leading, spacing: 15) {
            HStack {
                Caption(name: "Capture & approvals", icon: "shield.lefthalf.filled")
                Spacer()
                if let hub = m.hub {
                    Tag(title: hub.state, color: hub.state == "Listening" ? aqua : secondaryInk)
                }
                Button("Done") { dismiss() }.buttonStyle(GlassCommand()).keyboardShortcut(.cancelAction)
            }
            HStack {
                Segments(items: ["Capture", "Rules", "Approvals", "Storage"], value: $m.hubPage)
                Spacer()
                if let count = m.hub?.pending.count, count > 0 {
                    Button("\(count) waiting") { m.hubPage = "Approvals" }.foregroundStyle(gold)
                }
            }
            Hairline()
            if let hub = m.hub, let config = Binding($draft) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        switch m.hubPage {
                        case "Approvals": reviews(hub.pending)
                        case "Storage": retention(config)
                        case "Rules": rules(config)
                        default: capture(config, hub)
                        }
                    }.padding(.trailing, 8).padding(.vertical, 6).frame(maxWidth: .infinity, alignment: .leading)
                }
                Hairline()
                HStack {
                    if let error = m.captureError {
                        Text(error).font(.system(size: 12)).foregroundStyle(danger)
                    } else if config.wrappedValue != hub.config {
                        Text("Unsaved changes").foregroundStyle(gold)
                    } else {
                        Text("Policies apply to new gateway requests.").hintLabel()
                    }
                    Spacer()
                    if working { ProgressView().controlSize(.small) }
                    Button("Reset") { draft = hub.config }.disabled(working || hub.config == draft)
                    Button("Save changes") { save(config.wrappedValue) }
                        .prominentCommand().disabled(working || hub.config == draft)
                }
            } else {
                Text(m.host.lost ? "Restart monitoring to change capture settings." : "Reading local settings…")
                Spacer()
            }
            Hairline()
            HStack {
                CollectorBadge(m: m)
                Spacer()
                CollectorControls(m: m)
            }.font(.system(size: 12))
        }.padding(22).frame(width: 680, height: min(591, windowHeight - 95)).foregroundStyle(primaryInk).background(pane)
            .onChange(of: m.hub?.config, initial: true) { old, new in
                // Keep edits that are not saved yet.
                if draft == nil || draft == old { draft = new }
            }
            .task(id: [m.hubPage == "Storage" ? 1 : 0, m.revision]) {
                guard m.hubPage == "Storage" else { return }
                storage = try? await Bridge.relay.hub(GatewayStorage.self, "status")
            }
            .sheet(item: $inspect) { PayloadReader(payload: $0) }
            .alert("Clear saved captures?", isPresented: $confirm) {
                Button("Clear captures", role: .destructive) {
                    Task { await m.updateCapture("clear") }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text(
                    "Removes completed gateway records and saved Dev bodies from local storage. Usage history, daily totals, pending reviews and original files are kept."
                )
            }
    }

    func save(_ c: HubConfig) {
        guard (1024...65535).contains(c.port), (1...102400).contains(c.limit_mb),
            (1...3650).contains(c.days), (1...300).contains(c.timeout),
            c.rules.count <= 100, c.rules.allSatisfy({ $0.keyword.utf8.count <= 2048 })
        else {
            m.captureError = "Check port, retention, timeout and rule size."
            return
        }
        working = true
        Task {
            await m.updateCapture("configure", c)
            working = false
        }
    }

    @ViewBuilder func capture(_ c: Binding<HubConfig>, _ hub: HubState) -> some View {
        HStack {
            Toggle("Local API gateway", isOn: c.enabled).toggleStyle(.switch)
            Spacer()
            Text("127.0.0.1").hintLabel()
            TextField("Port", value: c.port, format: .number.grouping(.never)).frame(width: 78)
        }
        Note(
            text:
                "Only clients launched through this gateway can be reviewed. Direct connections remain log-only. HTTP and SSE support up to 32 MiB per body."
        )
        Hairline()
        Toggle("Dev recording", isOn: c.dev).toggleStyle(.switch)
        Note(
            text:
                "Save complete routed request and response bodies, plus new prompts, replies and tool data available in local logs. They may contain sensitive content. Standard keeps metadata and holds review bodies temporarily."
        )
        Hairline()
        Text("Launch in Terminal").fontWeight(.semibold)
        ForEach(["codex", "claude", "agy"].indices, id: \.self) { i in
            let tool = ["codex", "claude", "agy"][i]
            HStack {
                Text(agentName(agentApps[i])).frame(width: 96, alignment: .leading)
                Text(hub.config.origins[i]).hintLabel()
                Spacer()
                Button(copied == tool ? "Copied" : "Copy command") {
                    let path = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/agentsdash").path
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(
                        "'" + path.replacingOccurrences(of: "'", with: "'\\''") + "' via " + tool, forType: .string)
                    copied = tool
                }.disabled(hub.state != "Listening")
            }
        }
        Note(
            text:
                "Use API credentials. Antigravity requires the Gemini provider. Each command affects one launch. Verify activity in Network before relying on rules."
        )
    }

    @ViewBuilder func rules(_ c: Binding<HubConfig>) -> some View {
        HStack {
            Button("Add rule", systemImage: "plus") { c.rules.wrappedValue.append(Policy()) }
                .disabled(c.rules.wrappedValue.count >= 100)
            Spacer()
            Stepper("Deny after \(c.timeout.wrappedValue)s", value: c.timeout, in: 1...300)
                .fixedSize()
        }
        Note(
            text:
                "Up checks requests before sending. Down buffers the response before delivery. Block takes priority over Ask. Empty fields match all. Model and session use client-provided IDs available before sending."
        )
        ForEach(c.rules.wrappedValue.indices, id: \.self) { i in
            let rule = c.rules[i]
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("#\(i+1)").foregroundStyle(secondaryInk)
                    Picker("Agent", selection: rule.app) {
                        Text("All agents").tag("")
                        ForEach(agentApps, id: \.self) { Text(agentName($0)) }
                    }.labelsHidden().frame(width: 122)
                    Segments(items: ["Up", "Down", "Both"], value: rule.direction)
                    Spacer()
                    Segments(items: ["Ask", "Block"], value: rule.action)
                    Button {
                        c.rules.wrappedValue.remove(at: i)
                    } label: {
                        Image(systemName: "trash")
                    }.help("Remove rule")
                }
                TextField("Keyword or tool name · case insensitive", text: rule.keyword)
                HStack {
                    TextField("Model ID", text: rule.model)
                    TextField("Session ID", text: rule.session)
                    TextField("Project", text: rule.project)
                }
            }.padding(12).background(secondaryInk.opacity(0.07), in: RoundedRectangle(cornerRadius: 12))
        }
        if c.rules.wrappedValue.isEmpty {
            Label("No active rules", systemImage: "checkmark.shield").foregroundStyle(secondaryInk).padding(.top, 12)
        }
    }

    @ViewBuilder func reviews(_ items: [Review]) -> some View {
        if items.isEmpty {
            Label("No pending approvals", systemImage: "checkmark.circle").foregroundStyle(aqua)
            Note(text: "New requests also show in the menu bar. Unanswered reviews expire and are denied.")
        }
        ForEach(items) { r in
            HStack {
                Tag(title: r.side, color: r.side == "Up" ? aqua : mauve)
                Text(agentName(r.app)).bold()
                ModelName(id: r.model)
                Spacer()
                Text("Rule \(r.rule)   ·   \(r.host)").hintLabel()
            }
            HStack {
                Text("Expires in")
                Text(Date(ms: r.deadline), style: .timer).monospacedDigit()
                Spacer()
                Button("Inspect") { inspect = Payload(id: r.id, side: r.side) }
                Button("Deny", role: .destructive) { decide(r, false) }
                Button("Allow once") { decide(r, true) }.prominentCommand()
            }.disabled(working)
            Hairline()
        }
    }
    func decide(_ r: Review, _ allow: Bool) {
        working = true
        Task {
            await m.updateCapture("decide", Decision(id: r.id, side: r.side, allow: allow))
            working = false
        }
    }
    @ViewBuilder func retention(_ c: Binding<HubConfig>) -> some View {
        Pair(name: "Activity index", value: byteLabel(storage?.indexBytes))
        Pair(name: "Encrypted bodies", value: byteLabel(storage?.stored))
        Hairline()
        HStack {
            Text("Gateway and Dev retention")
            Spacer()
            TextField("Days", value: c.days, format: .number.grouping(.never)).frame(width: 82)
            Text("days").frame(width: 40)
        }
        HStack {
            Text("Body storage limit")
            Spacer()
            TextField("MiB", value: c.limit_mb, format: .number.grouping(.never)).frame(width: 82)
            Text("MiB").frame(width: 40)
        }
        Note(
            text:
                "Keep 1–3,650 days and 1–102,400 MiB. Oldest bodies expire first. Daily gateway totals stay when records expire. The activity index stays available when originals or captures expire. Keys live in the same private user folder."
        )
        Button("Clear captures…", role: .destructive) { confirm = true }
        Hairline()
        LoginSetting(m: m)
        Note(
            text:
                "Closing the window leaves monitoring active in the menu bar. Stop collector or quitting the app ends it and disconnects the gateway."
        )
    }
}
