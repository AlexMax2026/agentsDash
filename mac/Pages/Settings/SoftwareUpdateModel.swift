import SwiftUI

struct SoftwareUpdateStatus: Decodable, Sendable {
    struct Release: Decodable, Sendable {
        let version: String
        let notes: String
        let notesUrl: URL
        let downloadUrl: URL
        let size: Int64

        @MainActor var notesLink: URL? {
            let tag = AnnualPage.repository.absoluteString + "/releases/tag/v" + version
            return notesUrl.absoluteString == tag ? notesUrl : nil
        }

        @MainActor var downloadLink: URL? {
            let root = AnnualPage.repository.absoluteString + "/releases/download/v" + version + "/"
            guard downloadUrl.absoluteString.hasPrefix(root), downloadUrl.pathExtension == "dmg",
                downloadUrl.standardized.absoluteString == root + downloadUrl.lastPathComponent else { return nil }
            return downloadUrl
        }
    }

    let installed: String
    let daily: Bool
    let checkedAt: TimeInterval?
    let nextCheckIn: TimeInterval?
    let failed: Bool
    let ignored: Bool
    let release: Release?

    var pending: Release? { ignored ? nil : release }
}

@MainActor @Observable
final class SoftwareUpdateModel {
    #if AGENTSDASH_CLASSIC
        static let edition = "classic"
    #else
        static let edition = "modern"
    #endif
    enum Action: String { case status, auto, check, enable, disable, ignore, restore }
    typealias Request = @MainActor ([String]) async throws -> SoftwareUpdateStatus
    private let request: Request
    private(set) var status: SoftwareUpdateStatus?
    private(set) var active: Action?
    private(set) var issue: String?
    private(set) var revealRelease: UUID?
    private var deadline: Date?
    @ObservationIgnored private var timer: Task<Void, Never>?

    deinit { timer?.cancel() }

    init(request: Request? = nil) {
        if let request {
            self.request = request
        } else {
            // A network timeout must never hold up the dashboard or collector.
            let bridge = Bridge()
            self.request = { try await bridge.fetch(SoftwareUpdateStatus.self, $0) }
        }
    }

    func resume(at now: Date = Date()) async {
        guard active == nil else { return }
        if status == nil || issue != nil {
            await perform(.status)
        } else if status?.daily == true, let deadline {
            let remaining = deadline.timeIntervalSince(now)
            // A clock rollback can move the cached deadline outside the daily window.
            if remaining <= 0 || remaining > 24 * 60 * 60 { await perform(.auto) }
        }
    }

    func perform(_ action: Action) async {
        guard active == nil else { return }
        var arguments = ["software-update", Self.edition, action.rawValue]
        if action == .ignore {
            guard let version = status?.pending?.version else { return }
            arguments.append(version)
        }
        active = action
        issue = nil
        defer { active = nil }
        do {
            let result = try await request(arguments)
            let movedToTop = status?.release == nil && result.release != nil
            status = result
            if action == .check && !result.failed && movedToTop { revealRelease = UUID() }
            if result.daily && (action == .enable || (action == .status && result.nextCheckIn == 0)) {
                active = .auto
                status = try await request(["software-update", Self.edition, "auto"])
            }
            schedule()
        } catch {
            issue = "Couldn’t read or save update information. Try again."
        }
    }

    private func schedule() {
        timer?.cancel()
        timer = nil
        deadline = nil
        guard let status, status.daily, let delay = status.nextCheckIn else { return }
        deadline = Date().addingTimeInterval(delay)
        timer = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(max(1, delay))) } catch { return }
            // Let the helper recalculate the delay if the wall clock moved backwards.
            await self?.perform(.auto)
        }
    }
}
