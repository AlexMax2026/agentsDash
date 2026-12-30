import Darwin

enum AgentProcess {
    // Letter case separates the command line tools from the desktop apps of the same name.
    static func app(at path: String) -> String? {
        let name = path.split(separator: "/").last ?? ""
        if name == "claude" || path.contains("/claude/versions/") { return "Claude Code" }
        if name == "codex" || name.hasPrefix("codex-") { return "Codex" }
        if name == "agy" || path.lowercased().contains("antigravity") { return "agy" }
        return nil
    }

    static func app(of pid: pid_t, parent: (pid_t) -> pid_t) -> String? {
        var pid = pid
        // A chain is short. The limit only guards against a loop while IDs are reused.
        for _ in 0..<24 where pid > 1 {
            if let app = app(at: path(pid)) { return app }
            pid = parent(pid)
        }
        return nil
    }

    struct Entry {
        let parent: pid_t
        // Microseconds since 1970. With the ID it names one process.
        let start: UInt64
    }

    // Every process with its parent, from one call. That costs much less than asking each process.
    static func table() -> [pid_t: Entry] {
        var name = [CTL_KERN, KERN_PROC, KERN_PROC_ALL]
        var size = 0
        guard sysctl(&name, 3, nil, &size, nil, 0) == 0 else { return [:] }
        let stride = MemoryLayout<kinfo_proc>.stride
        // Room for processes that start between the two calls.
        var list = [kinfo_proc](repeating: kinfo_proc(), count: size / stride + 64)
        size = list.count * stride
        guard sysctl(&name, 3, &list, &size, nil, 0) == 0 else { return [:] }
        var table = [pid_t: Entry](minimumCapacity: size / stride)
        for info in list.prefix(size / stride) {
            let start = info.kp_proc.p_un.__p_starttime
            table[info.kp_proc.p_pid] = Entry(
                parent: info.kp_eproc.e_ppid, start: UInt64(start.tv_sec) * 1_000_000 + UInt64(start.tv_usec))
        }
        return table
    }

    static func all() -> [pid_t] {
        let count = proc_listallpids(nil, 0)
        guard count > 0 else { return [] }
        // Room for processes that start between the two calls.
        var pids = [pid_t](repeating: 0, count: Int(count) + 64)
        let filled = proc_listallpids(&pids, Int32(pids.count * MemoryLayout<pid_t>.size))
        return pids.prefix(Int(max(filled, 0))).filter { $0 > 0 }
    }

    static func usage(of pid: pid_t) -> rusage_info_v6? {
        var info = rusage_info_v6()
        let status = withUnsafeMutablePointer(to: &info) { info in
            info.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
                proc_pid_rusage(pid, RUSAGE_INFO_V6, $0)
            }
        }
        return status == 0 ? info : nil
    }

    static func parent(_ pid: pid_t) -> pid_t {
        var info = proc_bsdshortinfo()
        let size = Int32(MemoryLayout<proc_bsdshortinfo>.size)
        return proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, &info, size) == size ? pid_t(info.pbsi_ppid) : 0
    }

    private static func path(_ pid: pid_t) -> String {
        var buffer = [UInt8](repeating: 0, count: 4 * Int(MAXPATHLEN))
        let length = proc_pidpath(pid, &buffer, UInt32(buffer.count))
        return String(decoding: buffer.prefix(Int(max(length, 0))), as: UTF8.self)
    }
}
