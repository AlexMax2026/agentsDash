import AppKit
import SwiftUI

@main
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow?
    private let state = AppState(defaults: .standard)
    // Exiting before the resident handoff would stop monitoring.
    private var leaving = false
    private let invitation = StarInvitation(defaults: .standard)
    private var invitationDate: Date?
    static func main() {
        let application = NSApplication.shared
        let delegate = AppDelegate()
        application.delegate = delegate
        application.setActivationPolicy(.regular)
        application.appearance = NSAppearance(
            named: UserDefaults.standard.string(forKey: "theme") == "Light" ? .aqua : .darkAqua)
        withExtendedLifetime(delegate) { application.run() }
    }
    func applicationDidFinishLaunching(_ notification: Notification) {
        let menu = NSMenu()
        let app = NSMenu()
        app.addItem(withTitle: "Quit agentsDash", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        menu.addItem(withTitle: app.title, action: nil, keyEquivalent: "").submenu = app
        let file = NSMenu(title: "Window")
        file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        menu.addItem(withTitle: file.title, action: nil, keyEquivalent: "").submenu = file
        let edit = NSMenu(title: "Edit")
        for (name, action, key) in [
            ("Cut", "cut:", "x"), ("Copy", "copy:", "c"), ("Paste", "paste:", "v"), ("Select All", "selectAll:", "a"),
        ] {
            edit.addItem(withTitle: name, action: NSSelectorFromString(action), keyEquivalent: key)
        }
        menu.addItem(withTitle: edit.title, action: nil, keyEquivalent: "").submenu = edit
        NSApp.mainMenu = menu
        let frame = NSRect(x: 0, y: 0, width: 1216, height: 900)
        let win = NSWindow(
            contentRect: frame, styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        win.title = "agentsDash"
        win.titleVisibility = .hidden
        win.titlebarAppearsTransparent = true
        win.titlebarSeparatorStyle = .none
        // Center the system controls in the full-width header.
        win.toolbar = NSToolbar(identifier: "Header")
        win.toolbarStyle = .unifiedCompact
        win.backgroundColor = .clear
        win.isOpaque = false
        win.isMovableByWindowBackground = true
        win.isReleasedWhenClosed = false
        // Restoring the Resources page must not start a scan before the window is shown.
        state.windowVisible = win.occlusionState.contains(.visible)
        let view = NSHostingView(rootView: Dashboard(m: state, evaluations: EvalStore(defaults: .standard)))
        view.safeAreaRegions = []
        win.contentView = view
        win.minSize = DashboardLayout.minimum
        if let screen = NSScreen.main?.visibleFrame {
            win.setContentSize(NSSize(width: min(1216, screen.width - 36), height: min(948, screen.height - 34)))
        }
        if !win.setFrameUsingName("Main") { win.center() }
        win.setFrameAutosaveName("Main")
        self.window = win
        win.delegate = self
        // An open sheet must not keep this process alive after a quit or hold up a logout.
        NotificationCenter.default.addObserver(
            self, selector: #selector(sheetOpened), name: NSWindow.willBeginSheetNotification, object: nil)
        state.host.start(launch: Self.openMenuBar) { [weak self] in
            self?.leaving = true
            Task {
                await RequestExport.shared.cancel()
                NSApp.terminate(nil)
            }
        }
        win.makeKeyAndOrderFront(nil)
        state.windowVisible = win.occlusionState.contains(.visible)
        NSWorkspace.shared.notificationCenter.addObserver(
            self, selector: #selector(resumeUpdates), name: NSWorkspace.didWakeNotification, object: nil)
        resumeUpdates(notification)
        invitationDate = invitation.deadline()
        if let invitationDate {
            let delay = max(0, invitationDate.timeIntervalSinceNow)
            DispatchQueue.main.asyncAfter(wallDeadline: .now() + delay) { [weak self] in
                self?.presentInvitationIfDue()
            }
        }
        win.makeFirstResponder(nil)
        NSApp.activate()
    }
    func applicationDidBecomeActive(_ notification: Notification) {
        resumeUpdates(notification)
        presentInvitationIfDue()
    }

    @objc private func resumeUpdates(_ notification: Notification) {
        Task { await state.updates.resume() }
    }

    private func presentInvitationIfDue() {
        guard let due = invitationDate, due <= Date(), !leaving, NSApp.isActive,
            let window, window.isKeyWindow, window.isVisible, window.occlusionState.contains(.visible),
            window.attachedSheet == nil, NSApp.modalWindow == nil,
            !state.panel, state.detail == nil, state.problem == nil else { return }
        // Escape defers until the next launch. Only a button records an answer.
        invitationDate = nil
        let sheet = NSPanel(
            contentRect: .zero, styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: false)
        sheet.titlebarAppearsTransparent = true
        sheet.hidesOnDeactivate = false
        let view = NSHostingView(rootView: StarPrompt { [weak sheet, invitation] answer in
            guard let sheet, let parent = sheet.sheetParent else { return }
            parent.endSheet(sheet)
            guard let answer else { return }
            invitation.markAnswered()
            if answer == .openRepository { NSWorkspace.shared.open(AnnualPage.repository) }
        })
        sheet.contentView = view
        sheet.setContentSize(view.fittingSize)
        window.beginSheet(sheet, completionHandler: nil)
    }

    // Both processes must use the same folders.
    private static func openMenuBar() async throws {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.createsNewApplicationInstance = true
        configuration.environment = ProcessInfo.processInfo.environment.filter { $0.key.hasPrefix("AGENTSDASH_") }
        _ = try await NSWorkspace.shared.openApplication(at: MenuBarItem.url, configuration: configuration)
    }
    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls where url.scheme == "agentsdash" {
            switch url.host() {
            case "approvals": state.showCapture("Approvals")
            case "monitor": state.navigate(.monitor)
            case "overview": state.navigate(.overview)
            case "usage": state.navigate(.usage)
            default: break
            }
        }
    }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        // Never hold up a logout, restart or shutdown.
        let event = NSAppleEventManager.shared().currentAppleEvent
        let system = event?.attributeDescriptor(forKeyword: AEKeyword(kAEQuitReason)) != nil
        guard !leaving, !system else { return .terminateNow }
        guard mayStopExport("Quit agentsDash", button: "Quit") else { return .terminateCancel }
        if state.host.state?.gatewayListening == true,
            !confirmGatewayQuit(alternative: "Close the window instead to keep it running.")
        {
            return .terminateCancel
        }
        leave("quit")
        return .terminateCancel
    }
    @objc private func sheetOpened(_ notification: Notification) {
        let parent = notification.object as? NSWindow
        // The sheet is attached right after this notification.
        DispatchQueue.main.async { parent?.attachedSheet?.preventsApplicationTerminationWhenModal = false }
    }
    // An export runs in this process, so it ends with the window.
    private func mayStopExport(_ action: String, button: String) -> Bool {
        RequestExport.shared.task == nil
            || confirm(
                "\(action) and stop the export?", "The export has not finished, so its file will not be saved.",
                button: button)
    }
    private func leave(_ op: String) {
        leaving = true
        window?.orderOut(nil)
        Task {
            await RequestExport.shared.cancel()
            await state.host.leave(op)
            NSApp.terminate(nil)
        }
    }
}

extension AppDelegate: NSWindowDelegate {
    // Monitoring continues in the menu bar process after the window closes.
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if !leaving, mayStopExport("Close the window", button: "Close") { leave("closing") }
        return false
    }
    func windowDidBecomeKey(_ notification: Notification) { presentInvitationIfDue() }
    func windowDidEndSheet(_ notification: Notification) {
        DispatchQueue.main.async { [weak self] in self?.presentInvitationIfDue() }
    }
    // Keep reading while partially visible behind other windows.
    func windowDidChangeOcclusionState(_ notification: Notification) {
        state.windowVisible = window?.occlusionState.contains(.visible) == true
        presentInvitationIfDue()
    }
}

private struct StarPrompt: View {
    enum Choice { case neverAsk, openRepository }
    let finish: (Choice?) -> Void

    var body: some View {
        VStack(spacing: 0) {
            Text("Enjoying agentsDash?").fontWeight(.semibold)
            Text("A star on GitHub helps other people discover agentsDash.")
                .multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true).padding(.top, 7)
            HStack(spacing: 8) {
                Button { finish(.neverAsk) } label: {
                    Text("Never ask again").frame(maxWidth: .infinity, minHeight: 30)
                        .background(highlight, in: Capsule())
                }
                Button { finish(.openRepository) } label: {
                    Text("Star on GitHub").frame(maxWidth: .infinity, minHeight: 30)
                        .foregroundStyle(ink(0x151722, 0xFFFFFF)).background(aqua, in: Capsule())
                }
            }.buttonStyle(.plain).fontWeight(.medium).padding(.top, 18)
        }
        .font(.system(size: 13)).foregroundStyle(primaryInk).padding(20).frame(width: 320)
        .onExitCommand { finish(nil) }
    }
}
