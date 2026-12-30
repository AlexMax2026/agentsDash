import ServiceManagement
import SwiftUI

// Capture and Settings control the same nested menu bar login item.
struct LoginSetting: View {
    @ObservedObject var m: AppState
    @State private var status = SMAppService.Status.notRegistered
    @State private var working = false
    @State private var failed = false
    private var enabled: Bool { status == .enabled || status == .requiresApproval }

    var body: some View {
        SettingsRow("Start at login", note) {
            if status == .requiresApproval {
                Button("Open System Settings") { SMAppService.openSystemSettingsLoginItems() }
                    .buttonStyle(GlassCommand())
            }
            Toggle("Start at login", isOn: Binding(get: { enabled }, set: set))
                .labelsHidden().toggleStyle(.switch).controlSize(.small).disabled(working)
        }
        .onAppear { status = MenuBarItem.login.status }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            status = MenuBarItem.login.status
        }
    }

    private var note: String {
        if failed { return "Could not change startup. Check Login Items in System Settings." }
        if status == .requiresApproval { return "Allow agentsDash in Login Items & Extensions." }
        return "Monitor from the menu bar when you sign in. The window stays closed."
    }

    private func set(_ value: Bool) {
        guard value != enabled, !working else { return }
        working = true
        Task {
            let item = MenuBarItem.login
            do {
                if value { try item.register() } else { try await item.unregister() }
                failed = false
            } catch { failed = true }
            status = item.status
            working = false
            m.refresh()
        }
    }
}
