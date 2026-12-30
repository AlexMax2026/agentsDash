import Darwin
import Foundation
import IOKit

// CPU from the tick counts of each core, GPU from the statistics of its driver, memory from the
// VM statistics, temperature, fans and power from the SMC. None of them needs privileges.
final class UsageMeter {
    struct Reading {
        let cpu: Double
        let gpu, gpuMemory: Double?
        let memory, swap: Double
        let pressure: MacReading.Pressure
        let temperature, fan: Double?
        let load: Double
        let watts: Double?
    }

    private let host = mach_host_self()
    private var last: [UInt32]?
    // Apple silicon has its GPU built in, so it never comes or goes.
    private let accelerators = UsageMeter.accelerators()
    private let smc = SMC()
    // The processor temperature that the SMC derives itself. It runs above the hottest core sensor.
    private lazy var temperature = smc?.key("TVDC")
    // The draw of the whole Mac, which the SMC refreshes about once a second.
    private lazy var power = smc?.key("PSTR")
    private lazy var fans: [UInt32] = {
        var keys = [UInt32]()
        while let key = smc?.key("F\(keys.count)Ac") { keys.append(key) }
        return keys
    }()

    // Nil for the first reading, which only sets the starting point of the CPU.
    func read() -> Reading? {
        guard let ticks = ticks() else { return nil }
        defer { last = ticks }
        guard let last, last.count == ticks.count else { return nil }
        var busy = 0.0, total = 0.0
        for i in ticks.indices {
            // The counters are 32-bit and wrap.
            let passed = Double(ticks[i] &- last[i])
            if i % Int(CPU_STATE_MAX) != Int(CPU_STATE_IDLE) { busy += passed }
            total += passed
        }
        let gpu = gpu()
        return Reading(
            cpu: total > 0 ? busy / total : 0, gpu: gpu?.busy, gpuMemory: gpu?.memory, memory: memory(),
            swap: Self.swap(), pressure: Self.pressure(), temperature: temperature.flatMap { smc?.float($0) },
            fan: fans.compactMap { smc?.float($0) }.max(), load: Self.load(),
            watts: power.flatMap { smc?.float($0) }.flatMap { $0 >= 0 ? $0 : nil })
    }

    func reset() { last = nil }

    // The user, system, idle and nice ticks of each core.
    private func ticks() -> [UInt32]? {
        var cores: natural_t = 0
        var info: processor_info_array_t?
        var count: mach_msg_type_number_t = 0
        guard host_processor_info(host, PROCESSOR_CPU_LOAD_INFO, &cores, &info, &count) == KERN_SUCCESS, let info
        else { return nil }
        defer {
            let size = vm_size_t(Int(count) * MemoryLayout<integer_t>.stride)
            vm_deallocate(mach_task_self_, vm_address_t(bitPattern: info), size)
        }
        return info.withMemoryRebound(to: UInt32.self, capacity: Int(count)) {
            Array(UnsafeBufferPointer(start: $0, count: Int(cores) * Int(CPU_STATE_MAX)))
        }
    }

    // Counted as Memory Used in Activity Monitor: apps, wired and compressed.
    private func memory() -> Double {
        var stats = vm_statistics64()
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64>.stride / MemoryLayout<integer_t>.stride)
        let result = withUnsafeMutablePointer(to: &stats) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(host, HOST_VM_INFO64, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return 0 }
        let pages = Double(stats.internal_page_count) - Double(stats.purgeable_count)
            + Double(stats.wire_count) + Double(stats.compressor_page_count)
        return pages * Double(getpagesize())
    }

    private func gpu() -> (busy: Double, memory: Double?)? {
        accelerators.compactMap { service -> (busy: Double, memory: Double?)? in
            guard let stats = IORegistryEntryCreateCFProperty(
                service, "PerformanceStatistics" as CFString, kCFAllocatorDefault, 0)?
                .takeRetainedValue() as? [String: Any],
                let percent = (stats["Device Utilization %"] as? NSNumber)?.doubleValue else { return nil }
            return (min(max(percent / 100, 0), 1), (stats["In use system memory"] as? NSNumber)?.doubleValue)
        }.max { $0.busy < $1.busy }
    }

    private static func load() -> Double {
        var load = 0.0
        return getloadavg(&load, 1) == 1 ? load : 0
    }

    private static func swap() -> Double {
        var usage = xsw_usage()
        var size = MemoryLayout<xsw_usage>.size
        return sysctlbyname("vm.swapusage", &usage, &size, nil, 0) == 0 ? Double(usage.xsu_used) : 0
    }

    private static func pressure() -> MacReading.Pressure {
        var level: Int32 = 0
        var size = MemoryLayout<Int32>.size
        guard sysctlbyname("kern.memorystatus_vm_pressure_level", &level, &size, nil, 0) == 0 else { return .normal }
        return .init(rawValue: Int(level)) ?? .normal
    }

    private static func accelerators() -> [io_service_t] {
        var iterator: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &iterator)
            == KERN_SUCCESS else { return [] }
        defer { IOObjectRelease(iterator) }
        var services = [io_service_t]()
        while case let service = IOIteratorNext(iterator), service != 0 { services.append(service) }
        return services
    }
}
