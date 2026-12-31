import Foundation

enum CollectorCommand: String {
    case start = "resume"
    case stop = "pause"
    case calibrate
}

extension AppState {
    var busy: Bool { operation != nil || collection?.changing == true }
    var calibrating: Bool { calibration?.running == true }

    func follow(from old: HostState?, to new: HostState?) {
        // A short pass can end between two readings, so also look for a new end time.
        if old?.connection?.liveWords != new?.connection?.liveWords && new?.connection?.liveWords != true {
            live.hideRemoteWords()
        }
        let current = new?.calibration
        let ended = calibrating || (old != nil && current?.stamp != old?.calibration.stamp)
        if current?.running == true {
            calibrationResult?.cancel()
            calibration = current
        } else if ended {
            calibration = current
            calibrationResult?.cancel()
            calibrationResult = Task { [weak self] in
                do { try await Task.sleep(for: .seconds(7)) } catch { return }
                self?.calibration = nil
            }
        }
        // Let the first read finish despite its own checkpoints. Pick up later revisions on the next tick.
        let changed = old != nil
            && (old?.collection.active != new?.collection.active || old?.compared?.time != new?.compared?.time)
        if (current?.running != true && ended) || changed, !paused, !(isArchive && loading) { refresh() }
    }

    func openCalibration() {
        settingsRoute = SettingsRoute(.sources, "History calibration")
        navigate(.settings)
    }

    func control(_ command: CollectorCommand) {
        guard !busy && !(command == .calibrate && calibrating) else { return }
        operation = command
        problem = nil
        Task {
            defer { operation = nil }
            do {
                try await host.send(command.rawValue)
                if command == .calibrate { calibrationDue = false }
            } catch { problem = error.localizedDescription }
        }
    }
}
