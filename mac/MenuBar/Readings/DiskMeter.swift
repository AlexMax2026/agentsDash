import Foundation
import IOKit

// Bytes transferred by physical block drivers. Mounted images would count their backing disk twice.
struct DiskMeter {
    struct Counters {
        let read, write: UInt64
    }

    private var last: (time: ContinuousClock.Instant, devices: [UInt64: Counters])?

    mutating func read() -> MacReading.Disk? {
        sample(Self.counters(), at: .now)
    }

    mutating func sample(_ devices: [UInt64: Counters], at time: ContinuousClock.Instant) -> MacReading.Disk? {
        defer { last = (time, devices) }
        guard let last, time > last.time else { return nil }
        let seconds = (time - last.time) / .seconds(1)
        var read = 0.0, write = 0.0, measured = false
        for (id, now) in devices {
            // A newly attached or reset device needs a new baseline.
            guard let old = last.devices[id], now.read >= old.read, now.write >= old.write else { continue }
            measured = true
            read += Double(now.read - old.read)
            write += Double(now.write - old.write)
        }
        return measured ? .init(read: read / seconds, write: write / seconds) : nil
    }

    private static func counters() -> [UInt64: Counters] {
        var iterator: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOBlockStorageDriver"), &iterator)
            == KERN_SUCCESS else { return [:] }
        defer { IOObjectRelease(iterator) }
        var devices = [UInt64: Counters]()
        while case let driver = IOIteratorNext(iterator), driver != 0 {
            defer { IOObjectRelease(driver) }
            var id: UInt64 = 0
            var device: io_registry_entry_t = 0
            guard IORegistryEntryGetRegistryEntryID(driver, &id) == KERN_SUCCESS,
                  IORegistryEntryGetParentEntry(driver, kIOServicePlane, &device) == KERN_SUCCESS else { continue }
            defer { IOObjectRelease(device) }
            let info = IORegistryEntryCreateCFProperty(device, "Protocol Characteristics" as CFString, nil, 0)?
                .takeRetainedValue() as? [String: Any]
            guard info?["Physical Interconnect"] as? String != "Virtual Interface",
                  let stats = IORegistryEntryCreateCFProperty(driver, "Statistics" as CFString, nil, 0)?
                      .takeRetainedValue() as? [String: NSNumber],
                  let read = stats["Bytes (Read)"], let write = stats["Bytes (Write)"] else { continue }
            devices[id] = Counters(read: read.uint64Value, write: write.uint64Value)
        }
        return devices
    }
}
