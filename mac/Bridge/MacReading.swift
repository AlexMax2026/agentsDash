import Foundation

// The resident buffers an hour of menu bar samples for the window. CPU is a fraction of all cores (0–1).
struct MacReading: Codable, Equatable, Sendable {
    // Includes child processes.
    struct Agent: Codable, Equatable, Sendable {
        var cpu = 0.0
        // Bytes.
        var memory = 0.0
    }
    struct Disk: Codable, Equatable, Sendable {
        let read, write: Double
    }
    enum Pressure: Int, Codable, Sendable { case normal = 1, warning = 2, critical = 4 }

    // The end of the sample.
    let time: Int
    let cpu: Double
    let agents: [String: Agent]
    let gpu, gpuMemory: Double?
    let memory, swap: Double
    let pressure: Pressure
    // °C, and rpm of the fastest fan. Nil on a Mac without the sensor.
    let temperature, fan: Double?
    let load: Double
    // Bytes per second.
    let download, upload: Double
    let disk: Disk?
    // The whole Mac.
    let watts: Double?
    // The power helper answered. Its first sample takes a few seconds more.
    let helped: Bool
    let chip: ChipPower?
}

// Watts of the chip, which only root can read.
struct ChipPower: Codable, Equatable, Sendable {
    let cpu, gpu, neural: Double
    // The share of each app in the first two. Nil for the first sample.
    var agents: [String: Double]?
}

// One hour of readings as one average per minute, on the time axis of the Live chart.
struct MacHour: Equatable, Sendable {
    static let points = 60
    static let kept = 720

    struct Minute: Equatable, Sendable {
        // Gauge values (including memory pressure) at the end of this minute.
        var snapshot: MacReading?
        var cpu = 0.0
        var agents = [String: Double]()
        var watts, temperature: Double?
        var disk: MacReading.Disk?
        var download = 0.0, upload = 0.0
        var chip: ChipPower?
    }
    let end: Int
    // Nil for gaps such as sleep.
    let minutes: [Minute?]
    let latest: MacReading?
    // Nil for stale readings.
    let now: Minute?

    init(_ readings: [MacReading], end: Int) {
        self.end = end
        latest = readings.last
        var recent = MinuteTotals()
        var groups = [MinuteTotals](repeating: .init(), count: Self.points)
        for (index, reading) in readings.enumerated() {
            let age = end - reading.time
            // A reading can be a moment newer than the axis.
            let point = Self.points - 1 - max(0, age) / 60_000
            if point >= 0 { groups[point].add(reading) }
            if index >= readings.count - 12 && age < 60_000 { recent.add(reading) }
        }
        minutes = groups.map(\.average)
        now = recent.snapshot.map { end - $0.time < 30_000 } == true ? recent.average : nil
    }

    var blank: Int { minutes.firstIndex { $0 != nil } ?? Self.points }

    func time(_ point: Int) -> Int { end - (Self.points - 1 - point) * 60_000 }

    // Apps in a fixed order, so each keeps its place in a chart.
    func apps(in values: (Minute) -> [String: Double]?, from least: Double) -> [String] {
        var peaks = [String: Double]()
        for minute in minutes { peaks.merge(minute.flatMap(values) ?? [:], uniquingKeysWith: max) }
        return inAgentOrder(peaks.filter { $0.value >= least }.keys)
    }
    // An app below 1% for the whole hour is part of the rest.
    var busyApps: [String] { apps(in: \.agents, from: 0.01) }
    var poweredApps: [String] { apps(in: { $0.chip?.agents }, from: 0.5) }
}

private struct MinuteTotals {
    var snapshot: MacReading?
    var count = 0.0, cpu = 0.0, download = 0.0, upload = 0.0
    var agents = [String: Double]()
    var watts = 0.0, wattCount = 0.0, temperature = 0.0, temperatureCount = 0.0
    var read = 0.0, write = 0.0, diskCount = 0.0
    var chipCPU = 0.0, chipGPU = 0.0, neural = 0.0, chipCount = 0.0
    var split = [String: Double]()
    var splitCount = 0.0

    mutating func add(_ reading: MacReading) {
        snapshot = reading
        count += 1
        cpu += reading.cpu
        download += reading.download
        upload += reading.upload
        for (app, agent) in reading.agents { agents[app, default: 0] += agent.cpu }
        if let value = reading.watts {
            watts += value
            wattCount += 1
        }
        if let value = reading.temperature {
            temperature += value
            temperatureCount += 1
        }
        if let disk = reading.disk {
            read += disk.read
            write += disk.write
            diskCount += 1
        }
        if let chip = reading.chip {
            chipCPU += chip.cpu
            chipGPU += chip.gpu
            neural += chip.neural
            chipCount += 1
            // An empty split measures zero per app. A missing split has no measurement.
            if let parts = chip.agents {
                split.merge(parts, uniquingKeysWith: +)
                splitCount += 1
            }
        }
    }

    var average: MacHour.Minute? {
        guard count > 0 else { return nil }
        return MacHour.Minute(
            snapshot: snapshot, cpu: cpu / count, agents: agents.mapValues { $0 / count },
            watts: wattCount > 0 ? watts / wattCount : nil,
            temperature: temperatureCount > 0 ? temperature / temperatureCount : nil,
            disk: diskCount > 0 ? .init(read: read / diskCount, write: write / diskCount) : nil,
            download: download / count, upload: upload / count,
            chip: chipCount > 0 ? ChipPower(
                cpu: chipCPU / chipCount, gpu: chipGPU / chipCount, neural: neural / chipCount,
                agents: splitCount > 0 ? split.mapValues { $0 / splitCount } : nil) : nil)
    }
}
