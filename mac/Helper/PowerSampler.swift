import Foundation
import os

// Runs Apple's `powermetrics`, which needs root, and keeps its latest sample with the share of each
// agent. It stops soon after the last request, so it never runs unattended. Reading IOReport here
// cannot replace it: on the M5 Pro the CPU and neural engine energy only move while powermetrics samples.
final class PowerSampler: @unchecked Sendable {
    private let queue = DispatchQueue(label: PowerIdentity.service + ".sampler")
    private let log = Logger(subsystem: PowerIdentity.service, category: "power")
    private var process: Process?
    // Every sample is a property list that ends with a NUL byte.
    private var pending = Data()
    private var sample: ChipPower?
    private var asked = Date.distantPast
    private var shares = AgentShares()
    private var reported = false
    // The menu bar app reads every five seconds. One sample covers the same time.
    private static let length = 5.0, patience = 15.0

    func latest() -> ChipPower? {
        queue.sync {
            asked = Date()
            if process == nil { start() }
            return sample
        }
    }

    func stop() { queue.async { self.end() } }

    private func start() {
        let process = Process()
        let pipe = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/powermetrics")
        process.arguments = [
            "--samplers", "cpu_power,gpu_power,ane_power", "--sample-rate", "\(Int(Self.length * 1000))",
            "--format", "plist",
        ]
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        pipe.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            guard let self, !data.isEmpty else { return handle.readabilityHandler = nil }
            self.queue.async { self.receive(data) }
        }
        let id = ObjectIdentifier(process)
        process.terminationHandler = { [weak self] ended in
            let status = ended.terminationStatus
            guard let self else { return }
            self.queue.async {
                // A stop that a new start followed must not clear the new process.
                guard self.process.map(ObjectIdentifier.init) == id else { return }
                self.log.error("powermetrics ended with status \(status, privacy: .public)")
                self.end()
            }
        }
        do { try process.run() } catch {
            log.error("powermetrics did not start: \(error.localizedDescription, privacy: .public)")
            return
        }
        self.process = process
        watch()
    }

    private func watch() {
        queue.asyncAfter(deadline: .now() + Self.patience) { [weak self] in
            guard let self, self.process != nil else { return }
            if Date().timeIntervalSince(self.asked) > Self.patience { self.end() } else { self.watch() }
        }
    }

    private func end() {
        process?.terminate()
        process = nil
        sample = nil
        pending.removeAll()
        shares = AgentShares()
    }

    private func receive(_ data: Data) {
        guard process != nil else { return }
        pending.append(data)
        while let end = pending.firstIndex(of: 0) {
            let document = pending[pending.startIndex..<end]
            pending.removeSubrange(pending.startIndex...end)
            guard var next = parse(document) else { continue }
            next.agents = shares.read(cpu: next.cpu, gpu: next.gpu)
            sample = next
        }
    }

    // `*_power` is in milliwatts. Where it is missing, `*_energy` has the millijoules of the sample.
    private func parse(_ document: Data) -> ChipPower? {
        guard !document.isEmpty,
            let list = try? PropertyListSerialization.propertyList(from: document, format: nil) as? [String: Any]
        else { return nil }
        let chip = list["processor"] as? [String: Any] ?? [:]
        let seconds = (list["elapsed_ns"] as? NSNumber).map { $0.doubleValue / 1e9 } ?? 0
        func watts(_ part: String, in values: [String: Any]) -> Double? {
            if let power = values[part + "_power"] as? NSNumber { return power.doubleValue / 1000 }
            guard let energy = values[part + "_energy"] as? NSNumber, seconds > 0 else { return nil }
            return energy.doubleValue / 1000 / seconds
        }
        guard let cpu = watts("cpu", in: chip) else {
            if !reported {
                reported = true
                let keys = chip.keys.sorted().joined(separator: ",")
                log.error("No CPU power in the sample. It has: \(keys, privacy: .public)")
            }
            return nil
        }
        let gpu = watts("gpu", in: chip) ?? (list["gpu"] as? [String: Any]).flatMap { watts("gpu", in: $0) } ?? 0
        return ChipPower(cpu: cpu, gpu: gpu, neural: watts("ane", in: chip) ?? 0)
    }
}
