import Foundation

extension AgentsScene {
    // How long a finished turn stays in front of the sessions that still work.
    static let doneFor = 60_000

    static func read(_ report: LiveReport) -> (scene: Self, needing: Set<String>) {
        // Without a collector, nothing is known about the sessions.
        guard report.needs != nil else { return (Self(mood: .paused), []) }
        let board = LaneBoard(report)
        let done = board[.yours].contains { report.now - $0.state.since < doneFor }
        let needs = board[.needs], working = board[.working].filter { $0.state.phase != .limit }
        let mood: Mood = !needs.isEmpty ? .needs : done ? .done : !working.isEmpty ? .working : .idle
        return (Self(mood: mood, needs: needs.count, working: working.count), Set(needs.map(\.id)))
    }
}

extension IslandTrend {
    private struct Row {
        let name: String
        let rgb: Int
        let values: [Double]
    }

    init(live pace: OverviewPace, behind: [LiveReport.Behind]) {
        let lines = pace.lines
        var rows = lines.prefix(lines.count > 4 ? 3 : 4).map {
            Row(name: $0.series.name, rgb: $0.series.tone.swatches.night, values: $0.values)
        }
        if lines.count > 4 {
            let rest = lines.dropFirst(3)
            let totals = pace.totals.indices.map { i in
                rest.reduce(0.0) { $0 + ($1.values.indices.contains(i) ? $1.values[i] : 0) }
            }
            rows.append(Row(name: "Other", rgb: SeriesTone.neutral.swatches.night, values: totals))
        }
        self.init(rows, known: pace.known, day: false)
        // The cap has room for one name.
        self.behind = behind.label.flatMap { $0.count > 30 ? behind.time : $0 }
    }

    init(hours: [String: [Int]]) {
        let rows = inAgentOrder(hours.keys).map { app in
            Row(name: agentName(app), rgb: SeriesTone.app(app).swatches.night,
                values: (hours[app] ?? []).map(Double.init))
        }
        self.init(rows, known: 24, day: true)
    }

    private init(_ rows: [Row], known: Int, day: Bool) {
        let count = day ? 24 : OverviewPace.points
        let totals = (0..<count).map { i in
            rows.reduce(0.0) { $0 + ($1.values.indices.contains(i) ? $1.values[i] : 0) }
        }
        let peak = max(1, totals.prefix(known).max() ?? 0)
        func label(_ values: [Double]) -> String {
            if !day && known < count { return "—" }
            let value = day ? values.reduce(0, +) : (values.last ?? 0)
            return compact(Int(value.rounded()), digits: 3)
        }
        amount = label(totals)
        series = rows.map { row in
            let bars = (0..<count).map { i -> Int in
                guard i < known, row.values.indices.contains(i) else { return -1 }
                return Int((row.values[i] * 1000 / peak).rounded())
            }
            let name = String(decoding: row.name.utf8.prefix(40), as: UTF8.self)
            return Series(name: name, amount: label(row.values), rgb: row.rgb, bars: bars)
        }
    }
}

extension MacScene {
    init?(_ readings: [MacReading], end: Int) {
        let hour = MacHour(readings, end: end)
        guard let now = hour.now, let latest = hour.latest else { return nil }
        func whole(_ value: Double) -> Int { Int(value.rounded()) }
        cpu = whole(now.cpu * 100)
        temperature = latest.temperature.map(whole)
        watts = now.watts.map(whole)
        gpu = latest.gpu.map { whole($0 * 100) }
        memory = gigabytes(latest.memory)
        download = transferRate(now.download)
        upload = transferRate(now.upload)
        total = hour.minutes.map { $0.map { whole($0.cpu * 100) } ?? -1 }
        power = hour.minutes.map { $0?.watts.map(whole) ?? -1 }
    }

    func looksLike(_ other: Self) -> Bool {
        func near(_ a: Int?, _ b: Int?) -> Bool { abs((a ?? 0) - (b ?? 0)) <= 1 && (a == nil) == (b == nil) }
        return near(cpu, other.cpu) && near(temperature, other.temperature) && near(watts, other.watts)
            && needs == other.needs
    }
}

extension IslandScene {
    func looksLike(_ other: Self) -> Bool {
        switch (self, other) {
        case (.agents(let a), .agents(let b)): a == b
        case (.mac(let a), .mac(let b)): a.looksLike(b)
        default: false
        }
    }
}
