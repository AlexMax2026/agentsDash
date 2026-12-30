import Foundation

// Measures this Mac every five seconds, whether or not a window is open, so the last hour is ready
// when one opens. A reading takes about 3 ms, most of it for the list of processes.
@MainActor
final class MacSampler {
    nonisolated static let period = Duration.seconds(5)

    private let meters = Meters()
    private let power = PowerClient()
    private var running: Task<Void, Never>?

    func start(_ deliver: @escaping (MacReading) -> Void) {
        guard running == nil else { return }
        running = Task {
            while !Task.isCancelled {
                if let reading = await read() { deliver(reading) }
                try? await Task.sleep(for: Self.period, tolerance: .milliseconds(250))
            }
        }
    }

    private func read() async -> MacReading? {
        async let answer = power.read()
        guard let sample = await meters.read() else { return nil }
        let (use, traffic) = (sample.use, sample.traffic)
        var helped = false
        var chip: ChipPower?
        if case .replied(let power) = await answer { (helped, chip) = (true, power) }
        return MacReading(
            time: Date().ms, cpu: use.cpu, agents: sample.agents, gpu: use.gpu, gpuMemory: use.gpuMemory,
            memory: use.memory, swap: use.swap, pressure: use.pressure, temperature: use.temperature, fan: use.fan,
            load: use.load, download: traffic.download, upload: traffic.upload, disk: sample.disk, watts: use.watts, helped: helped,
            chip: chip)
    }
}

private actor Meters {
    struct Sample: Sendable {
        let use: UsageMeter.Reading
        let agents: [String: MacReading.Agent]
        let traffic: (download: Double, upload: Double)
        let disk: MacReading.Disk?
    }
    private let usage = UsageMeter()
    private var network = NetworkMeter(), agents = AgentMeter(), disk = DiskMeter()
    private var last: ContinuousClock.Instant?
    private let cores = Double(ProcessInfo.processInfo.activeProcessorCount)

    // Nil for the first reading and for the first one after sleep, which would average over it.
    func read() -> Sample? {
        let now = ContinuousClock.now
        let passed = last.map { now - $0 }
        last = now
        if passed.map({ $0 > MacSampler.period * 3 }) == true {
            usage.reset()
            network.reset()
            disk = DiskMeter()
            agents.reset()
        }
        let (use, traffic, apps, storage) = (usage.read(), network.read(), agents.read(), disk.read())
        guard let use, let traffic, let apps, let passed else { return nil }
        let capacity = cores * (passed / .seconds(1))
        // The two CPU counters are read a moment apart, so an app can seem to use more than all of it.
        return Sample(
            use: use, agents: apps.mapValues { .init(cpu: min(use.cpu, $0.seconds / capacity), memory: $0.memory) },
            traffic: traffic, disk: storage)
    }
}
