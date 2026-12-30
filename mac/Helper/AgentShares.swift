import Darwin
import Foundation
import IOKit

// The watts of each agent: its share of the measured CPU and GPU power since the last sample. For the
// CPU that is the energy the kernel bills to its processes, for the GPU the time of its Metal clients.
// The billed energy only works as a share. It leaves out what the cores have in common.
struct AgentShares {
    private struct Process {
        let start, energy: UInt64
        let app: String?
    }
    private var processes = [pid_t: Process]()
    // Nanoseconds by the registry entry of each Metal client.
    private var clients = [UInt64: UInt64]()
    private var started = false

    mutating func read(cpu: Double, gpu: Double) -> [String: Double]? {
        let energy = energy(), time = gpuTime()
        defer { started = true }
        guard started else { return nil }
        var watts = [String: Double]()
        for (measured, use) in [(cpu, energy), (gpu, time)] where use.total > 0 {
            for (app, part) in use.apps { watts[app, default: 0] += measured * part / use.total }
        }
        return watts
    }

    private struct Use {
        var total = 0.0
        var apps = [String: Double]()
        mutating func add(_ amount: UInt64, _ app: String?) {
            total += Double(amount)
            if let app { apps[app, default: 0] += Double(amount) }
        }
    }

    // A process that is new started since the last sample, so all of its energy counts.
    private mutating func energy() -> Use {
        var use = Use()
        var next = [pid_t: Process]()
        for pid in AgentProcess.all() {
            guard let info = AgentProcess.usage(of: pid) else { continue }
            let known = processes[pid].flatMap { $0.start == info.ri_proc_start_abstime ? $0 : nil }
            let app = known == nil ? AgentProcess.app(of: pid, parent: AgentProcess.parent) : known?.app
            next[pid] = Process(start: info.ri_proc_start_abstime, energy: info.ri_energy_nj, app: app)
            let before = known?.energy ?? 0
            if info.ri_energy_nj > before { use.add(info.ri_energy_nj - before, app) }
        }
        processes = next
        return use
    }

    private mutating func gpuTime() -> Use {
        var use = Use()
        var next = [UInt64: UInt64]()
        var services: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &services)
            == KERN_SUCCESS else { return use }
        Self.each(in: services) { accelerator in
            var entries: io_iterator_t = 0
            guard IORegistryEntryCreateIterator(
                accelerator, kIOServicePlane, IOOptionBits(kIORegistryIterateRecursively), &entries) == KERN_SUCCESS
            else { return }
            Self.each(in: entries) { entry in
                guard let (pid, time) = Self.client(entry) else { return }
                var id: UInt64 = 0
                IORegistryEntryGetRegistryEntryID(entry, &id)
                next[id] = time
                let before = clients[id] ?? 0
                if time > before { use.add(time - before, processes[pid]?.app) }
            }
        }
        clients = next
        return use
    }

    // Its process and GPU time, from properties such as "pid 619, WindowServer".
    private static func client(_ entry: io_registry_entry_t) -> (pid_t, UInt64)? {
        func property(_ key: String) -> Any? {
            IORegistryEntryCreateCFProperty(entry, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
        }
        guard let creator = property("IOUserClientCreator") as? String, creator.hasPrefix("pid "),
            let pid = pid_t(creator.dropFirst(4).prefix(while: \.isNumber)),
            let uses = property("AppUsage") as? [[String: Any]] else { return nil }
        return (pid, uses.reduce(0) { $0 + (($1["accumulatedGPUTime"] as? NSNumber)?.uint64Value ?? 0) })
    }

    private static func each(in iterator: io_iterator_t, _ body: (io_registry_entry_t) -> Void) {
        defer { IOObjectRelease(iterator) }
        while case let entry = IOIteratorNext(iterator), entry != 0 {
            body(entry)
            IOObjectRelease(entry)
        }
    }
}
