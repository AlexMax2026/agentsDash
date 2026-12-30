import AppKit
import SwiftUI

@main
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow?
    private let state = AppState(defaults: .standard)
    // Set once this process may exit. Until then, exiting would also end monitoring.
    private var leaving = false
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
        win.makeFirstResponder(nil)
        NSApp.activate()
    }
    // The menu bar app monitors. It uses the same folders as this window.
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
    // Closing the window ends this process and gives back its memory. Monitoring continues.
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if !leaving, mayStopExport("Close the window", button: "Close") { leave("closing") }
        return false
    }
    // The Monitor page keeps reading behind other apps, but not when nobody can see it.
    func windowDidChangeOcclusionState(_ notification: Notification) {
        state.windowVisible = window?.occlusionState.contains(.visible) == true
    }
}
