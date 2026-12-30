import AppKit
import SwiftUI

@MainActor
final class StatusMenu: NSObject, NSMenuDelegate, NSPopoverDelegate {
    private let commands = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private let panel = NSPopover()
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    let island: (any Island)? = if #available(macOS 27.3, *) { IslandController() } else { nil }
    private var state: HostState?
    private var issue: String?
    private var failed = false
    private var showing = false
    private var shown = ""

    override init() {
        super.init()
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.delegate = self
        commands.menu = menu
        commands.button?.image = NSImage(systemSymbolName: "ellipsis", accessibilityDescription: "agentsDash menu")
        commands.button?.toolTip = "agentsDash menu"
        item.button?.target = self
        item.button?.action = #selector(togglePanel)
        _ = item.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])
        panel.behavior = .transient
        panel.delegate = self
        update()
    }

    @objc private func togglePanel() {
        guard let button = item.button else { return }
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true
            || failed || state?.ending == true || state?.collection.changing == true
            || state?.collection.state == .failed || state?.collection.state == .delayed {
            panel.performClose(nil)
            commands.button?.performClick(nil)
            return
        }
        if panel.isShown { return panel.performClose(nil) }
        let content = MenuPanel(navigate: { [weak self] page in
            self?.panel.performClose(nil)
            self?.show(page)
        }, resize: { [weak self] size in
            self?.panel.contentSize = size
        })
        let controller = NSHostingController(rootView: content)
        panel.contentViewController = controller
        panel.contentSize = controller.view.fittingSize
        panel.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
    }

    func popoverDidClose(_ notification: Notification) {
        // Discard the view and its refresh task while the menu bar is idle.
        panel.contentViewController = nil
    }

    func receive(_ message: HostMessage) {
        if var report = message.live {
            report.useOwnClock()
            report.restrictRemoteWords(state?.connection?.liveWords)
            island?.receive(report)
            return
        }
        if let state = message.state {
            self.state = state
            island?.receive(state)
            issue = nil
        }
        if let error = message.error { issue = error }
        if let fatal = message.fatal {
            issue = fatal
            failed = true
        }
        update()
        if state?.ending == true || failed { panel.performClose(nil) }
        if showing, let menu = commands.menu { menuNeedsUpdate(menu) }
    }

    private var title: String {
        if failed { return "Monitoring could not start" }
        if state?.ending == true { return state?.evaluating == true ? "Finishing a paid request…" : "Quitting…" }
        return state?.collection.title ?? "Starting collector…"
    }
    private var approvals: Int { state?.gateway?.pending.count ?? 0 }
    private var needs: Int { state?.attention ?? 0 }
    private var waiting: Int { approvals + needs }

    private func update() {
        let symbol =
            switch state?.collection.state {
            case _ where failed: "exclamationmark.triangle"
            case _ where waiting > 0: "hand.raised.fill"
            case .delayed, .failed: "exclamationmark.triangle"
            case .paused: "pause.circle"
            case .starting, .running, .stopping, nil: String?.none
            }
        // Progress arrives several times a second. Redraw only what a reader could notice.
        let appearance = "\(symbol ?? "") \(waiting) \(title)"
        guard appearance != shown else { return }
        shown = appearance
        item.button?.image = MenuBarIcon.image(symbol: symbol, description: "agentsDash, \(title)")
        item.button?.title = waiting > 0 ? " \(waiting)" : ""
        item.button?.imagePosition = .imageLeading
        item.button?.toolTip = "agentsDash · \(title)"
    }

    func menuWillOpen(_ menu: NSMenu) { panel.performClose(nil); showing = true }
    func menuDidClose(_ menu: NSMenu) { showing = false }
    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        note(title, in: menu)
        if state?.gatewayListening == true { note("Gateway listening", in: menu) }
        if let issue = issue ?? state?.collection.issue { note(issue, in: menu) }
        menu.addItem(.separator())
        if state?.ending == true {
            note("Quitting now can leave that request's result unknown.", in: menu)
            add("Quit now", #selector(quitNow), to: menu)
            return
        }
        add("Open agentsDash", #selector(open), to: menu)
        if approvals > 0 {
            add("Review \(approvals) approval\(approvals == 1 ? "" : "s")…", #selector(review), to: menu)
        }
        if needs > 0 {
            add(needsLabel(needs) + "…", #selector(monitor), to: menu)
            for item in state?.attentionByComputer ?? [] where item.count > 0 {
                add("\(item.count) on \(item.name)", #selector(monitor), to: menu)
            }
        }
        if island?.waits == true { add("Show in Dynamic Island", #selector(showIsland), to: menu) }
        menu.addItem(.separator())
        if let collection = state?.collection, !failed {
            if collection.active || collection.state == .stopping {
                add("Stop collector", #selector(pause), to: menu, enabled: !collection.changing)
            } else {
                add("Start collector", #selector(resume), to: menu, enabled: !collection.changing)
            }
            menu.addItem(.separator())
        }
        add("Quit agentsDash", #selector(quit), to: menu)
    }

    private func note(_ title: String, in menu: NSMenu) {
        let line = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        line.isEnabled = false
        menu.addItem(line)
    }

    private func add(_ title: String, _ action: Selector, to menu: NSMenu, enabled: Bool = true) {
        let entry = NSMenuItem(title: title, action: action, keyEquivalent: "")
        entry.target = self
        entry.isEnabled = enabled
        menu.addItem(entry)
    }

    // The window lives in its own process. It keeps using the folders this one was given.
    private var configuration: NSWorkspace.OpenConfiguration {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.environment = ProcessInfo.processInfo.environment.filter { $0.key.hasPrefix("AGENTSDASH_") }
        return configuration
    }
    @objc private func open() {
        NSWorkspace.shared.openApplication(at: Bundle.dashboard, configuration: configuration) { [weak self] _, error in
            self?.report(error)
        }
    }
    @objc private func review() { show("approvals") }
    @objc private func monitor() { show("monitor") }
    private func show(_ page: String) {
        if let url = URL(string: "agentsdash://" + page) { show(url) }
    }
    func show(_ url: URL) {
        NSWorkspace.shared.open([url], withApplicationAt: Bundle.dashboard, configuration: configuration) {
            [weak self] _, error in self?.report(error)
        }
    }
    nonisolated private func report(_ error: (any Error)?) {
        guard let reason = error?.localizedDescription else { return }
        DispatchQueue.main.async { MainActor.assumeIsolated { self.issue = reason } }
    }

    @objc private func showIsland() {
        guard let state else { return }
        var request = IslandRequest(state.island)
        request.ask = true
        Host.send("island", request)
    }
    @objc private func pause() { Host.send("pause") }
    @objc private func resume() { Host.send("resume") }
    @objc func quit() {
        if failed { _exit(0) }
        guard state?.gatewayListening != true || confirmGatewayQuit() else { return }
        Host.send("quit", QuitRequest())
    }
    @objc private func quitNow() { Host.send("quit", QuitRequest(now: true)) }
}
