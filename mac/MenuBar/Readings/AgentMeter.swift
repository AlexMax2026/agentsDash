import Darwin

// CPU time and memory of each app with everything it started. A build is mostly short processes that
// end between two readings, so the time that a parent collects from its ended children counts too.
struct AgentMeter {
    struct Use: Equatable {
        // Seconds of one core since the last reading.
        var seconds = 0.0
        var memory = 0.0
    }
    struct Record: Equatable {
        var parent: pid_t
        let start: UInt64
        // Core seconds of its own, and of the children it collected.
        var own, collected: Double
        var memory = 0.0
        var app: String?
    }

    // Only processes of an app, since the others count for nothing.
    private var last = [pid_t: Record]()
    // The app of every process, found when it first appeared.
    private var owners = [pid_t: Owner]()
    private var started = false
    private struct Owner {
        let start: UInt64
        let app: String?
    }
    private static let tick: Double = {
        var base = mach_timebase_info_data_t()
        mach_timebase_info(&base)
        return Double(base.numer) / Double(base.denom) / 1e9
    }()

    // Nil for the first reading, which only sets the starting point.
    mutating func read() -> [String: Use]? {
        let table = AgentProcess.table()
        var owners = [pid_t: Owner](minimumCapacity: table.count)
        var now = [pid_t: Record]()
        for (pid, entry) in table {
            let owner = self.owners[pid].flatMap { $0.start == entry.start ? $0 : nil }
                ?? Owner(start: entry.start, app: AgentProcess.app(of: pid) { table[$0]?.parent ?? 0 })
            owners[pid] = owner
            guard let app = owner.app else { continue }
            guard let info = AgentProcess.usage(of: pid) else {
                // It has ended, but its parent has not collected it yet.
                if let ended = last[pid] { now[pid] = ended }
                continue
            }
            let known = last[pid].flatMap { $0.start == entry.start ? $0 : nil }
            now[pid] = Record(
                parent: known?.parent ?? entry.parent, start: entry.start,
                own: Double(info.ri_user_time + info.ri_system_time) * Self.tick,
                collected: Double(info.ri_child_user_time + info.ri_child_system_time) * Self.tick,
                memory: Double(info.ri_phys_footprint), app: app)
        }
        self.owners = owners
        defer { (last, started) = (now, true) }
        return started ? Self.uses(from: last, to: now) : nil
    }

    mutating func reset() { (last, owners, started) = ([:], [:], false) }

    static func uses(from last: [pid_t: Record], to now: [pid_t: Record]) -> [String: Use] {
        func survives(_ pid: pid_t) -> Bool { now[pid].map { $0.start == last[pid]?.start } ?? false }
        var uses = [String: Use]()
        var collected = [pid_t: Double]()
        for (pid, record) in now {
            let known = last[pid].flatMap { $0.start == record.start ? $0 : nil }
            collected[pid] = record.collected - (known?.collected ?? 0)
            guard let app = record.app else { continue }
            uses[app, default: Use()].seconds += max(0, record.own - (known?.own ?? 0))
            uses[app, default: Use()].memory += record.memory
        }
        // The ancestor that collected an ended process also got the time that was counted while it ran.
        for (pid, record) in last where !survives(pid) {
            var parent = record.parent
            for _ in 0..<24 where !survives(parent) {
                guard let next = last[parent] else { break }
                parent = next.parent
            }
            collected[parent]? -= record.own + record.collected
        }
        for (pid, extra) in collected where extra > 0 {
            if let app = now[pid]?.app { uses[app]?.seconds += extra }
        }
        return uses
    }
}
