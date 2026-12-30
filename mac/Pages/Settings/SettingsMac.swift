import SwiftUI

struct MonitoringSettings: View {
    @ObservedObject var m: AppState
    @ObservedObject var helper: PowerHelper
    @Environment(\.dashboardActive) private var active
    private var reading: Bool { active && !m.paused }

    var body: some View {
        SettingsBlock("Monitoring") {
            SettingsGroup {
                SettingsRow("System metrics", "CPU, GPU, memory, network, temperature and total power.") {
                    Tag(title: "On")
                }
                Hairline()
                SettingsRow("Power per agent", note) {
                    HStack(spacing: 9) {
                        Tag(title: state, color: color)
                        if let action { Button(action.title, action: action.perform).buttonStyle(GlassCommand()) }
                    }.disabled(helper.working)
                }
            }
        }
        .task(id: reading) {
            guard reading else { return }
            // Approval happens in System Settings. Check on return, then with each new sample.
            helper.refresh(m.mac.readings)
            await m.mac.follow(m.host)
        }
        .onReceive(m.mac.$readings.dropFirst()) { readings in
            if reading { helper.refresh(readings) }
        }
    }

    private var state: String {
        switch helper.status {
        case .absent: "Not set up"
        case .waiting: "Waiting for approval"
        case .on: "On"
        case .silent: "Not answering"
        case .failed: "Not set up"
        case .unavailable: "Not available"
        }
    }
    private var color: Color {
        switch helper.status {
        case .on: aqua
        case .waiting, .silent, .failed: gold
        case .absent, .unavailable: secondaryInk
        }
    }
    private var action: (title: String, perform: () -> Void)? {
        switch helper.status {
        case .absent: ("Allow…", helper.allow)
        case .waiting: ("Open System Settings", helper.openSettings)
        case .on: ("Remove", helper.remove)
        case .silent: ("Repair", helper.repair)
        case .failed: ("Try again", helper.allow)
        case .unavailable: nil
        }
    }
    private var note: String {
        switch helper.status {
        case .absent:
            "Shows how many watts each agent draws. macOS asks for approval once. Everything else works without it."
        case .waiting: "Turn on agentsDash in System Settings, under Login Items & Extensions."
        case .on:
            "A read-only helper uses administrator privileges to measure chip power. It stops when agentsDash quits."
        case .silent: "macOS did not start the helper. Repair registers it again and may ask for approval."
        case .failed(let reason), .unavailable(let reason): reason
        }
    }
}

struct IslandSettings: View {
    @ObservedObject var m: AppState

    private var island: IslandState { m.host.state?.island ?? IslandState() }

    var body: some View {
        SettingsBlock("Preview") {
            IslandPreview(scene: island.shows, opens: island.opens)
            SettingsGroup {
                SettingsRow("Show Dynamic Island", note) {
                    Toggle("Dynamic Island", isOn: choice(\.on)).labelsHidden().toggleStyle(.switch).controlSize(.small)
                }
                if island.on, island.status == .blocked || island.status == .failed || island.status == .waiting {
                    Hairline()
                    HStack {
                        Tag(title: island.status == .blocked ? "Blocked by macOS" : "Not showing", color: gold)
                        Spacer()
                        if island.status == .blocked {
                            Button("Open System Settings") {
                                guard let url = URL(string: "x-apple.systempreferences:com.apple.Notifications-Settings.extension")
                                else { return }
                                NSWorkspace.shared.open(url)
                            }.buttonStyle(GlassCommand())
                        }
                        Button("Try again") { m.change(IslandRequest(island), show: true) }.buttonStyle(GlassCommand())
                    }.padding(.vertical, 10)
                }
            }.disabled(m.host.state == nil)
        }
        SettingsBlock("Content") {
            SettingsGroup {
                SettingsRow("Show", island.shows.detail, anchor: "Island content") {
                    Segments(
                        items: IslandState.Scene.allCases.map(\.label),
                        value: Binding(
                            get: { island.shows.label },
                            set: { label in
                                guard let scene = IslandState.Scene.allCases.first(where: { $0.label == label }) else { return }
                                var next = IslandRequest(island)
                                next.shows = scene
                                m.change(next)
                            }))
                }
                Hairline()
                SettingsRow("Expand on alerts", "Includes approvals and stalled sessions.") {
                    Toggle("Expand on alerts", isOn: choice(\.opens)).labelsHidden().toggleStyle(.switch)
                        .controlSize(.small)
                }
            }.disabled(m.host.state == nil)
        }
    }

    private var note: String {
        guard island.on else { return "Shows your agents beside the camera, even while this window is closed." }
        return switch island.status {
        case .blocked: "Live Activities are off for agentsDash. Turn them on in System Settings."
        case .failed: "macOS did not start it. Try again while this window is in front."
        case .waiting: "macOS starts it only when you ask."
        case .showing, .off: "Click an alert to open Monitor. Other trends open Monitor or Overview."
        }
    }

    private func choice(_ key: WritableKeyPath<IslandRequest, Bool>) -> Binding<Bool> {
        Binding(
            get: { IslandRequest(island)[keyPath: key] },
            set: {
                var next = IslandRequest(island)
                next[keyPath: key] = $0
                m.change(next, show: next.on && !island.on)
            })
    }
}

extension AppState {
    func change(_ island: IslandRequest, show: Bool = false) {
        var request = island
        request.ask = show
        // Only an app in front can start the island, so the menu bar app takes that place for a moment.
        if show { NSApp.yieldActivation(toApplicationWithBundleIdentifier: PowerIdentity.client) }
        Task {
            do { try await host.send("island", request) } catch { problem = error.localizedDescription }
        }
    }
}

// After a login the island waits for the user. Opening the window is enough of a wish to see it.
struct IslandStart: ViewModifier {
    @ObservedObject var m: AppState
    @State private var asked = false

    func body(content: Content) -> some View {
        content
            .onChange(of: m.host.state?.island.status) { _, status in
                if status == .blocked || status == .off { asked = false }
                start()
            }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in start() }
    }

    private func start() {
        guard !asked, NSApp.isActive, let island = m.host.state?.island, island.status == .waiting else { return }
        asked = true
        m.change(IslandRequest(island), show: true)
    }
}
