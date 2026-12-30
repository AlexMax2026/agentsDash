import ActivityKit
import AppKit

// Live Activities require macOS 27.3; the rest of the menu bar app runs on older systems.
@MainActor
protocol Island: AnyObject {
    var waits: Bool { get }
    func receive(_ next: HostState)
    func receive(_ reading: MacReading)
    func receive(_ report: LiveReport)
}

// Keeps one Live Activity beside the camera in the menu bar app so it persists when the window closes.
// macOS starts an activity only for a frontmost app with a key window, though any app can update it later.
@available(macOS 27.3, *)
@MainActor
final class IslandController: Island {
    private var state = IslandState()
    private var active = false, ending = false
    private var status = IslandState.Status.off
    private var starting = false, updating = false, asleep = false
    private var pending = false

    private var sessions: AgentsScene?
    private var needing = Set<String>()
    private var trend: IslandTrend?
    private var trendKey: TrendKey?
    private var trendRead: Task<Void, Never>?

    private struct TrendKey: Equatable {
        let day: Bool
        let minute: Int
    }
    // A session began to need the user, and the island has not opened for it yet.
    private var calls = false
    private var readings = [MacReading]()
    private var drawn = Date.distantPast

    // `Activity` cannot cross threads, so it is looked up by its identifier.
    private var activity: String?
    private var sent: (scene: IslandScene, date: Date)?
    // An update costs the system work even when nothing visible changes. Readings come every five
    // seconds, so the island follows every third one.
    private static let pace: TimeInterval = 12, quiet: TimeInterval = 25, stale: TimeInterval = 45

    init() {
        // A crash leaves an activity behind. Taken by identifier now, so this cannot end a new one.
        let leftovers = Activity<IslandAttributes>.activities.map(\.id)
        Task.detached { for id in leftovers { await Self.end(id) } }
        // Authorization can change in System Settings while the app stays open. Wait for
        // the dashboard to be foreground again before starting an approved activity.
        Task { [weak self] in
            let info = ActivityAuthorizationInfo()
            for await enabled in info.activityEnablementUpdates {
                guard let self else { return }
                guard state.on, !ending else { continue }
                if !enabled {
                    let previous = activity
                    (activity, sent) = (nil, nil)
                    clearTrend()
                    report(.blocked)
                    if let previous { await Self.end(previous) }
                } else if status == .blocked, !showing {
                    report(.waiting)
                }
            }
        }
        let center = NSWorkspace.shared.notificationCenter
        for (name, sleeps) in [
            (NSWorkspace.screensDidSleepNotification, true), (NSWorkspace.screensDidWakeNotification, false),
        ] {
            center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.asleep = sleeps
                    if sleeps { self?.clearTrend() }
                    self?.sent = nil
                    self?.update()
                }
            }
        }
    }

    private var showing: Bool { activity != nil || starting }
    // It is switched on, but macOS needs the user to start it.
    var waits: Bool { state.on && !showing && !ending }

    func receive(_ next: HostState) {
        let asked = next.island.asked > state.asked
        let changed = next.island.on != state.on || next.island.shows != state.shows
            || next.collection.active != active
        if active != next.collection.active {
            sessions = nil
            needing.removeAll()
            calls = false
        }
        (state, active, ending) = (next.island, next.collection.active, next.ending)
        if changed || ending { clearTrend() }
        guard state.on, !ending else {
            if activity != nil || status != .off { Task { await stop() } }
            return
        }
        if asked, activity == nil, !starting {
            Task { await start() }
            return
        }
        if !showing, status == .off { report(allowed ? .waiting : .blocked) }
        if changed { update() }
    }

    func receive(_ reading: MacReading) {
        readings = (readings + [reading]).suffix(MacHour.kept)
        follow()
    }

    // The host sends one every few seconds while agents work.
    func receive(_ report: LiveReport) {
        let next = AgentsScene.read(report)
        calls = calls || !next.needing.isSubset(of: needing)
        if next.needing.isEmpty { calls = false }
        let turned = calls || next.scene.mood != sessions?.mood || next.scene.needs != sessions?.needs
        (sessions, needing) = (next.scene, next.needing)
        if turned { update() } else { follow() }
    }

    private func follow() { if Date().timeIntervalSince(drawn) > Self.pace { update() } }

    private var allowed: Bool { ActivityAuthorizationInfo().areActivitiesEnabled }

    private func clearTrend() {
        trendRead?.cancel()
        trendRead = nil
        trendKey = nil
        trend = nil
    }

    // Reuse the existing island heartbeat. Overview only gains a new full minute once a minute.
    private func refreshTrend(day: Bool) {
        let key = TrendKey(day: day, minute: Date().ms / 60_000)
        guard trendKey != key else { return }
        if trendKey?.day != day { clearTrend() }
        trendRead?.cancel()
        trendKey = key
        trendRead = Task { [weak self] in
            let summary = try? await MenuSummary.read(day ? .day : .live)
            guard let self, !Task.isCancelled, trendKey == key else { return }
            trendRead = nil
            if day {
                trend = summary?.hours.map { IslandTrend(hours: $0) }
            } else {
                trend = summary?.pace.map { IslandTrend(live: $0, behind: summary?.behind ?? []) }
            }
            update()
        }
    }

    private var scene: IslandScene {
        var agents = active ? sessions ?? AgentsScene(mood: .reading) : AgentsScene(mood: .paused)
        if state.shows == .mac, var mac = MacScene(readings, end: Date().ms) {
            mac.needs = agents.needs
            return .mac(mac)
        }
        agents.day = state.shows == .day
        if active && !asleep && agents.mood != .paused {
            refreshTrend(day: agents.day)
            agents.trend = trend
        }
        return .agents(agents)
    }

    private func report(_ next: IslandState.Status) {
        guard next != status else { return }
        status = next
        Host.send("island-status", IslandReport(status: next))
    }

    private func start() async {
        guard allowed else { return report(.blocked) }
        // An app that was just replaced can still be known with its old extension.
        LSRegisterURL(Bundle.main.bundleURL as CFURL, true)
        starting = true
        defer { starting = false }
        let front = NSWorkspace.shared.frontmostApplication
        let window = KeyWindow()
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
        var started = false
        // The system counts this app as in front a moment after it activates.
        for delay in [0.4, 0.6, 1, 1.5] where !started && state.on && !ending {
            try? await Task.sleep(for: .seconds(delay))
            guard state.on, !ending, allowed else { break }
            let scene = scene
            if let next = try? Activity.request(attributes: IslandAttributes(), content: content(scene)) {
                (activity, sent, started) = (next.id, (scene, Date()), true)
            }
        }
        window.close()
        // Hand the keyboard back, unless the user already moved on.
        if NSApp.isActive, let front, front != .current {
            NSApp.yieldActivation(to: front)
            front.activate(from: .current)
        }
        if !state.on || ending {
            await stop()
        } else if !allowed {
            report(.blocked)
        } else {
            report(started ? .showing : .failed)
            if started { update() }
        }
    }

    private func stop() async {
        clearTrend()
        if let activity {
            self.activity = nil
            await Self.end(activity)
        }
        sent = nil
        // The app quits once this arrives.
        report(.off)
    }

    private func update() {
        guard state.on, !ending, let activity, !asleep else { return }
        if updating { pending = true; return }
        pending = false
        drawn = Date()
        switch Self.find(activity)?.activityState {
        case .active, .stale: break
        case .dismissed:
            // The user closed it at the camera, which switches it off.
            self.activity = nil
            var request = IslandRequest(state)
            request.on = false
            return Host.send("island", request)
        default:
            // Ended by the system, for example at its time limit.
            self.activity = nil
            return report(.waiting)
        }
        let scene = scene
        let opens = calls && state.opens
        if !opens, let sent, Date().timeIntervalSince(sent.date) < Self.quiet, scene.looksLike(sent.scene) { return }
        (sent, calls, updating) = ((scene, Date()), false, true)
        let content = content(scene), call = opens ? scene.sentence : nil
        Task.detached {
            let alert = call.map {
                AlertConfiguration(title: "agentsDash", body: LocalizedStringResource(stringLiteral: $0), sound: .default)
            }
            await Self.find(activity)?.update(content, alertConfiguration: alert)
            await MainActor.run {
                self.updating = false
                // A summary or alert may have arrived during ActivityKit's update.
                if self.pending { self.update() }
            }
        }
    }

    private func content(_ scene: IslandScene) -> ActivityContent<IslandAttributes.ContentState> {
        // Without updates the island turns gray instead of showing old numbers.
        ActivityContent(
            state: .init(scene: scene), staleDate: Date().addingTimeInterval(Self.stale), relevanceScore: 100)
    }

    private nonisolated static func find(_ id: String) -> Activity<IslandAttributes>? {
        Activity<IslandAttributes>.activities.first { $0.id == id }
    }
    private nonisolated static func end(_ id: String) async {
        await find(id)?.end(nil, dismissalPolicy: .immediate)
    }
}

// Invisible. It makes the menu bar app an app in front while the activity starts.
private final class KeyWindow: NSWindow {
    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: 1, height: 1), styleMask: .borderless, backing: .buffered, defer: false)
        isReleasedWhenClosed = false
        backgroundColor = .clear
        isOpaque = false
        hasShadow = false
        ignoresMouseEvents = true
    }
    override var canBecomeKey: Bool { true }
}
