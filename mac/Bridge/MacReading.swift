import Foundation

// What this Mac did during one sample. The menu bar app measures it, the resident process keeps the
// last hour of them, and the window reads them from there. Shares of the CPU are of all cores, 0 to 1.
struct MacReading: Codable, Equatable, Sendable {
    // What one app of the monitor used, with everything it started.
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
    // As many samples as the last hour can hold.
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
    // Nil where nothing was measured, such as before the start or during sleep.
    let minutes: [Minute?]
    let latest: MacReading?
    // The average of the last minute. Nil when the latest reading is too old to say anything about now.
    let now: Minute?

    init(_ readings: [MacReading], end: Int) {
        self.end = end
        latest = readings.last
        let recent = readings.suffix(12).filter { end - $0.time < 60_000 }
        now = recent.last.map { end - $0.time < 30_000 } == true ? Minute(recent) : nil
        var groups = [[MacReading]](repeating: [], count: Self.points)
        for reading in readings {
            let age = end - reading.time
            // A reading can be a moment newer than the axis.
            let point = Self.points - 1 - max(0, age) / 60_000
            if point >= 0 { groups[point].append(reading) }
        }
        minutes = groups.map { $0.isEmpty ? nil : Minute($0) }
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

extension MacHour.Minute {
    init(_ readings: [MacReading]) {
        func mean(_ values: [Double]) -> Double { values.isEmpty ? 0 : values.reduce(0, +) / Double(values.count) }
        func means(_ parts: [[String: Double]]) -> [String: Double] {
            parts.reduce(into: [:]) { $0.merge($1, uniquingKeysWith: +) }.mapValues { $0 / Double(parts.count) }
        }
        snapshot = readings.last
        cpu = mean(readings.map(\.cpu))
        agents = means(readings.map { $0.agents.mapValues(\.cpu) })
        let draws = readings.compactMap(\.watts)
        watts = draws.isEmpty ? nil : mean(draws)
        let heat = readings.compactMap(\.temperature)
        temperature = heat.isEmpty ? nil : mean(heat)
        let disks = readings.compactMap(\.disk)
        if !disks.isEmpty {
            disk = .init(read: mean(disks.map(\.read)), write: mean(disks.map(\.write)))
        }
        download = mean(readings.map(\.download))
        upload = mean(readings.map(\.upload))
        let chips = readings.compactMap(\.chip)
        if !chips.isEmpty {
            let split = chips.compactMap(\.agents)
            chip = ChipPower(
                cpu: mean(chips.map(\.cpu)), gpu: mean(chips.map(\.gpu)), neural: mean(chips.map(\.neural)),
                agents: split.isEmpty ? nil : means(split))
        }
    }
}
