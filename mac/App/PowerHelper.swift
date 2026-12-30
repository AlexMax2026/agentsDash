import AppKit
import Security
import ServiceManagement

// The approval of the root helper that reads watts per agent. This app registers it, macOS asks the
// user once in System Settings, and the menu bar app talks to it.
@MainActor
final class PowerHelper: ObservableObject {
    enum Status: Equatable {
        case absent, waiting, on
        // Approved, but macOS does not start it.
        case silent
        // macOS did not accept the request.
        case failed(String)
        // This copy of the app cannot ask.
        case unavailable(String)
    }

    @Published private(set) var status = Status.absent
    @Published private(set) var working = false

    private var service: SMAppService { .daemon(plistName: PowerIdentity.daemon) }
    // Readings from before the approval say nothing about the helper.
    private var since = 0
    private static let grace = 25_000

    // macOS ties the approval to the copy that asked first and silently refuses every other one. The
    // helper itself answers only an app signed by its own team.
    private static let obstacle: String? = {
        let folder = Bundle.main.bundleURL.resolvingSymlinksInPath().deletingLastPathComponent()
        let applications = FileManager.default.urls(for: .applicationDirectory, in: .localDomainMask).first
        if folder.standardizedFileURL.path != applications?.standardizedFileURL.path {
            return "Move agentsDash to the Applications folder first. macOS ties the approval to that copy."
        }
        return team == nil ? "This copy has no developer signature, and macOS starts the helper only for one that has." : nil
    }()

    private static var team: String? {
        var code: SecStaticCode?
        var details: CFDictionary?
        guard SecStaticCodeCreateWithPath(Bundle.main.bundleURL as CFURL, [], &code) == errSecSuccess, let code,
            SecCodeCopySigningInformation(code, SecCSFlags(rawValue: kSecCSSigningInformation), &details)
                == errSecSuccess else { return nil }
        return (details as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String
    }

    // Called while Settings or Overview is open. The approval happens in another app.
    func refresh(_ readings: [MacReading]) {
        if let obstacle = Self.obstacle { return set(.unavailable(obstacle)) }
        guard !working else { return }
        switch service.status {
        case .enabled:
            if status == .waiting { since = Date().ms + Self.grace }
            let last = readings.suffix(3)
            set(last.count == 3 && last.allSatisfy { !$0.helped && $0.time > since } ? .silent : .on)
        case .requiresApproval: set(.waiting)
        // macOS says "not found" for a helper that was never registered.
        case .notRegistered, .notFound:
            if case .failed = status { return }
            set(.absent)
        @unknown default: set(.failed("macOS reported an unknown approval state."))
        }
    }

    func allow() {
        do {
            try service.register()
            set(service.status == .enabled ? .on : .waiting)
        } catch {
            // Registering also fails while the approval is pending.
            set(service.status == .requiresApproval ? .waiting : .failed(error.localizedDescription))
        }
        since = Date().ms + Self.grace
        if status == .waiting { openSettings() }
    }

    func openSettings() { SMAppService.openSystemSettingsLoginItems() }

    func remove() { change { self.set(.absent) } }

    // The registration names one exact build of the helper. A new one needs a new registration.
    func repair() { change { self.allow() } }

    private func change(_ next: @escaping () -> Void) {
        working = true
        Task {
            try? await service.unregister()
            working = false
            next()
        }
    }

    private func set(_ next: Status) {
        if status != next { status = next }
    }
}
