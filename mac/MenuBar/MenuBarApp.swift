import AppKit

@main
@MainActor
final class MenuBarApp: NSObject, NSApplicationDelegate {
    private var menu: StatusMenu?
    private let sampler = MacSampler()
    private var activity: (any NSObjectProtocol)?

    static func main() {
        let application = NSApplication.shared
        let delegate = MenuBarApp()
        application.delegate = delegate
        application.setActivationPolicy(.accessory)
        withExtendedLifetime(delegate) { application.run() }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let menu = StatusMenu()
        self.menu = menu
        Host.start(helper: Bundle.helper) { [weak self] message in
            menu.receive(message)
            if let state = message.state { self?.keepAwake(state) }
        }
        sampler.start { reading in
            Host.send("reading", reading)
            menu.island?.receive(reading)
        }
    }

    private func keepAwake(_ state: HostState) {
        if state.needsFullSpeed, activity == nil {
            activity = ProcessInfo.processInfo.beginActivity(
                options: .userInitiatedAllowingIdleSystemSleep, reason: "Following AI tool logs and paired computers")
        } else if !state.needsFullSpeed, let activity {
            ProcessInfo.processInfo.endActivity(activity)
            self.activity = nil
        }
    }

    // A click on the island arrives here, because the island belongs to this app.
    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls where url.scheme == "agentsdash" { menu?.show(url) }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        // Never hold up a logout, restart or shutdown.
        let event = NSAppleEventManager.shared().currentAppleEvent
        if event?.attributeDescriptor(forKeyword: AEKeyword(kAEQuitReason)) != nil { _exit(0) }
        // The process exits by itself once it has settled its work.
        menu?.quit()
        return .terminateCancel
    }
}
