import Darwin

// Wi-Fi and Ethernet traffic from the 64-bit counters of the interfaces. Only `en` interfaces
// count: a VPN carries traffic that its link carries again, and loopback never leaves the Mac.
struct NetworkMeter {
    private var last: (received: UInt64, sent: UInt64, time: ContinuousClock.Instant)?
    // Kept between readings. Asking for the size first makes the kernel build the list twice.
    private var buffer = [UInt8](repeating: 0, count: 32 * 1024)

    // Bytes per second. Nil for the first reading, which only sets the starting point.
    mutating func read() -> (download: Double, upload: Double)? {
        guard let (received, sent) = counters() else { return nil }
        let now = ContinuousClock.now
        defer { last = (received, sent, now) }
        guard let last, now > last.time else { return nil }
        let seconds = (now - last.time) / .seconds(1)
        // A counter that went down belongs to an interface that went away or was reset.
        func rate(_ now: UInt64, _ then: UInt64) -> Double { now >= then ? Double(now - then) / seconds : 0 }
        return (rate(received, last.received), rate(sent, last.sent))
    }

    mutating func reset() { last = nil }

    private mutating func counters() -> (UInt64, UInt64)? {
        var mib: [Int32] = [CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0]
        var length = buffer.count
        if sysctl(&mib, u_int(mib.count), &buffer, &length, nil, 0) != 0 {
            guard errno == ENOMEM, sysctl(&mib, u_int(mib.count), nil, &length, nil, 0) == 0 else { return nil }
            // Room for a few interfaces that appear meanwhile.
            buffer = [UInt8](repeating: 0, count: length + 4096)
            length = buffer.count
            guard sysctl(&mib, u_int(mib.count), &buffer, &length, nil, 0) == 0 else { return nil }
        }
        var received: UInt64 = 0, sent: UInt64 = 0
        buffer.withUnsafeBytes { raw in
            var offset = 0
            while offset + MemoryLayout<if_msghdr>.size <= length {
                let header = raw.loadUnaligned(fromByteOffset: offset, as: if_msghdr.self)
                guard header.ifm_msglen > 0 else { break }
                let end = min(offset + Int(header.ifm_msglen), length)
                if Int32(header.ifm_type) == RTM_IFINFO2, offset + MemoryLayout<if_msghdr2>.size <= end {
                    let message = raw.loadUnaligned(fromByteOffset: offset, as: if_msghdr2.self)
                    if message.ifm_flags & IFF_UP != 0, message.ifm_flags & IFF_LOOPBACK == 0,
                        Self.name(raw, after: offset, end: end)?.hasPrefix("en") == true
                    {
                        received += message.ifm_data.ifi_ibytes
                        sent += message.ifm_data.ifi_obytes
                    }
                }
                offset = end
            }
        }
        return (received, sent)
    }

    // From the address that follows the message. `if_indextoname` would list every interface again.
    private static func name(_ raw: UnsafeRawBufferPointer, after message: Int, end: Int) -> String? {
        let link = message + MemoryLayout<if_msghdr2>.size
        let start = link + MemoryLayout<sockaddr_dl>.offset(of: \.sdl_data)!
        guard start <= end, Int32(raw[link + MemoryLayout<sockaddr_dl>.offset(of: \.sdl_family)!]) == AF_LINK
        else { return nil }
        let count = Int(raw[link + MemoryLayout<sockaddr_dl>.offset(of: \.sdl_nlen)!])
        return start + count <= end ? String(decoding: raw[start..<start + count], as: UTF8.self) : nil
    }
}
