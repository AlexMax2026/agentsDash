import Foundation
import IOKit

// Reads float keys of the SMC, which any user may do. Each read is a round trip of about 170 µs,
// so a meter reads one key that the SMC derives instead of many sensors.
final class SMC {
    private var connection: io_connect_t = 0

    init?() {
        let service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSMC"))
        guard service != 0 else { return nil }
        defer { IOObjectRelease(service) }
        guard IOServiceOpen(service, mach_task_self_, 0, &connection) == KERN_SUCCESS else { return nil }
    }

    deinit { IOServiceClose(connection) }

    func key(_ name: String) -> UInt32? {
        let key = Self.code(name)
        var request = Request(key: key, command: Self.info)
        guard call(&request), request.keyInfo.dataType == Self.code("flt "), request.keyInfo.dataSize == 4 else {
            return nil
        }
        return key
    }

    func float(_ key: UInt32) -> Double? {
        var request = Request(key: key, command: Self.read)
        request.keyInfo.dataSize = 4
        guard call(&request) else { return nil }
        let value = withUnsafeBytes(of: request.bytes) { $0.load(as: Float.self) }
        return value.isFinite ? Double(value) : nil
    }

    private func call(_ request: inout Request) -> Bool {
        var output = Request()
        var size = MemoryLayout<Request>.stride
        let result = IOConnectCallStructMethod(
            connection, Self.handleEvent, &request, MemoryLayout<Request>.stride, &output, &size)
        request = output
        return result == KERN_SUCCESS && output.result == 0
    }

    private static let handleEvent: UInt32 = 2
    private static let read: UInt8 = 5, info: UInt8 = 9
    private static func code(_ name: String) -> UInt32 { name.utf8.reduce(0) { $0 << 8 | UInt32($1) } }

    // The 80-byte request of AppleSMC. The padding reproduces the layout of the C struct.
    private struct KeyInfo {
        var dataSize: UInt32 = 0, dataType: UInt32 = 0
        var attributes: UInt8 = 0
        var padding: (UInt8, UInt8, UInt8) = (0, 0, 0)
    }
    private struct Request {
        var key: UInt32 = 0
        var version: (UInt8, UInt8, UInt8, UInt8, UInt16) = (0, 0, 0, 0, 0)
        var limits: (UInt16, UInt16, UInt32, UInt32, UInt32) = (0, 0, 0, 0, 0)
        var keyInfo = KeyInfo()
        var result: UInt8 = 0, status: UInt8 = 0, command: UInt8 = 0
        var data: UInt32 = 0
        var bytes: (UInt64, UInt64, UInt64, UInt64) = (0, 0, 0, 0)

        init() {}
        init(key: UInt32, command: UInt8) { (self.key, self.command) = (key, command) }
    }
}
