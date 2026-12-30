import Foundation

// One private connection to the resident process. The protocol is in src/app/host/socket.rs.
final class HostSocket: Sendable {
    private let descriptor: Int32

    init() throws {
        guard let path = agentsdash_host_socket() else { throw Self.failure(ENOENT) }
        defer { agentsdash_free(path) }
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = UnsafeBufferPointer(start: path, count: strlen(path) + 1)
        guard bytes.count <= MemoryLayout.size(ofValue: address.sun_path) else { throw Self.failure(ENAMETOOLONG) }
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes.map { UInt8(bitPattern: $0) }) }
        descriptor = socket(AF_UNIX, SOCK_STREAM, 0)
        guard descriptor >= 0 else { throw Self.failure(errno) }
        var on: Int32 = 1
        setsockopt(descriptor, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(descriptor, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        var user = uid_t(), group = gid_t()
        guard connected == 0, getpeereid(descriptor, &user, &group) == 0, user == geteuid() else {
            let code = errno
            Darwin.close(descriptor)
            throw Self.failure(code)
        }
    }

    deinit { Darwin.close(descriptor) }

    private static func failure(_ code: Int32) -> NSError { NSError(domain: NSPOSIXErrorDomain, code: Int(code)) }

    // Requests are small and the other side always reads, so a write does not wait.
    func send(_ request: Data) throws {
        try (request + [10]).withUnsafeBytes { buffer in
            var rest = buffer[...]
            while !rest.isEmpty {
                let count = write(descriptor, UnsafeRawBufferPointer(rebasing: rest).baseAddress, rest.count)
                if count < 0, errno == EINTR { continue }
                guard count > 0 else { throw Self.failure(errno) }
                rest = rest.dropFirst(count)
            }
        }
    }

    func lines() -> AsyncStream<Data> {
        AsyncStream { stream in
            Thread.detachNewThread { [self] in
                var pending = Data(), chunk = [UInt8](repeating: 0, count: 64 * 1024)
                while true {
                    let count = read(descriptor, &chunk, chunk.count)
                    if count < 0, errno == EINTR { continue }
                    guard count > 0 else { break }
                    pending.append(contentsOf: chunk[..<count])
                    while let end = pending.firstIndex(of: 10) {
                        stream.yield(Data(pending[..<end]))
                        pending = Data(pending[(end + 1)...])
                    }
                }
                stream.finish()
            }
        }
    }

    func close() { shutdown(descriptor, SHUT_RDWR) }
}
