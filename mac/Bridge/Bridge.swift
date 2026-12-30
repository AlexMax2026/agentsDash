import Foundation
import os

func jsonArg<T: Encodable>(_ value: T) throws -> String {
    String(decoding: try JSONEncoder().encode(value), as: UTF8.self)
}

actor Bridge {
    private static let ignoreBrokenPipe: Void = { signal(SIGPIPE, SIG_IGN) }()
    init() {
        _ = Self.ignoreBrokenPipe
    }

    static let shared = Bridge()
    static let relay = Bridge()
    static let traffic = Bridge()
    static let status = Bridge()
    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    private func launch(
        _ arguments: [String], stdin: Pipe? = nil, errors: Pipe? = nil
    ) throws -> (process: Process, output: Pipe) {
        let process = Process()
        process.executableURL = Bundle.helper
        process.arguments = arguments
        let out = Pipe()
        process.standardOutput = out
        process.standardError = errors ?? FileHandle.nullDevice
        if let stdin { process.standardInput = stdin }
        try process.run()
        return (process, out)
    }
    private func finish(_ child: (Process, Pipe), errors: Pipe, checkCancellation: Bool = false) throws -> Data {
        let (process, out) = child
        // Drain both pipes together so a long error cannot block the helper.
        let handle = errors.fileHandleForReading
        let text = OSAllocatedUnfairLock(initialState: Data())
        let reader = DispatchWorkItem {
            let data = handle.readDataToEndOfFile()
            text.withLock { $0 = data }
        }
        DispatchQueue.global(qos: .userInitiated).async(execute: reader)
        let data = out.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        reader.wait()
        if checkCancellation { try Task.checkCancellation() }
        guard process.terminationStatus == 0 else {
            throw Failure(
                message: process.arguments?.first == "inspect"
                    ? "Original record unavailable or changed."
                    : Self.explain(text.withLock { $0 }))
        }
        return data
    }
    private static func explain(_ errors: Data) -> String {
        let text = String(decoding: errors, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        let reason = text.hasPrefix("Error: ") ? String(text.dropFirst(7)) : text
        guard !reason.isEmpty else {
            return "The local collector stopped without giving a reason. Try again."
        }
        return "The local collector could not complete this operation.\n\n\(reason.prefix(500))"
    }
    func run(_ arguments: [String], input: Data? = nil) throws -> Data {
        let errors = Pipe()
        guard let input else { return try finish(launch(arguments, errors: errors), errors: errors) }
        let stdin = Pipe()
        let child = try launch(arguments, stdin: stdin, errors: errors)
        // Drain stdout concurrently. A helper can reply before it finishes reading.
        let handle = stdin.fileHandleForWriting
        let failed = OSAllocatedUnfairLock(initialState: false)
        let writer = DispatchWorkItem {
            do {
                try handle.write(contentsOf: input)
                try handle.close()
            } catch {
                try? handle.close()
                failed.withLock { $0 = true }
            }
        }
        DispatchQueue.global(qos: .userInitiated).async(execute: writer)
        let output = Result { try finish(child, errors: errors) }
        writer.wait()
        if failed.withLock({ $0 }) {
            throw Failure(message: "Could not send the full request to the local collector. Try again.")
        }
        return try output.get()
    }
    func export(_ scope: String, to target: URL, progress: @Sendable (Int64) -> Void) async throws {
        try Task.checkCancellation()
        // The OS chooses a private replacement directory on the target volume.
        // Only remove this export's file, including on cancellation and ENOSPC.
        let folder = try FileManager.default.url(
            for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: target, create: true)
        defer { rmdir(folder.path) }
        let temporary = folder.appendingPathComponent("requests.tmp")
        let fd = open(temporary.path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0o600)
        guard fd >= 0 else { throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno)) }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer {
            try? file.close()
            unlink(temporary.path)
        }
        let child = try launch(["export", scope])
        try await withTaskCancellationHandler {
            let input = child.output.fileHandleForReading
            do {
                var bytes: Int64 = 0
                var lastUpdate: Int64 = 0
                var ending = Data()
                while try autoreleasepool(invoking: {
                    try Task.checkCancellation()
                    guard let part = try input.read(upToCount: 64 * 1024), !part.isEmpty else { return false }
                    try file.write(contentsOf: part)
                    ending = part.count >= 2 ? Data(part.suffix(2)) : Data((ending + part).suffix(2))
                    bytes += Int64(part.count)
                    if bytes - lastUpdate >= 1024 * 1024 {
                        progress(bytes)
                        lastUpdate = bytes
                    }
                    return true
                }) {}
                child.process.waitUntilExit()
                try Task.checkCancellation()
                guard child.process.terminationReason == .exit, child.process.terminationStatus == 0,
                    ending == Data("}\n".utf8)
                else {
                    throw Failure(message: "Request export did not finish. Check free space and source access.")
                }
                try file.synchronize()
                try file.close()
                try Task.checkCancellation()
                guard rename(temporary.path, target.path) == 0 else {
                    throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno))
                }
            } catch {
                try? input.close()
                if child.process.isRunning { child.process.terminate() }
                child.process.waitUntilExit()
                try Task.checkCancellation()
                throw error
            }
        } onCancel: {
            if child.process.isRunning { child.process.terminate() }
        }
    }

    func fetch<T: Decodable & Sendable>(_ type: T.Type, _ arguments: [String]) async throws -> T {
        try JSONDecoder().decode(type, from: await fetchData(arguments))
    }

    func fetchData(_ arguments: [String]) async throws -> Data {
        try Task.checkCancellation()
        let errors = Pipe()
        let child = try launch(arguments, errors: errors)
        // Register after launch so cancellation during spawn also sees a running child.
        // Always drain the pipe and reap the child before returning the actor to the next read.
        let data = try await withTaskCancellationHandler {
            try finish(child, errors: errors, checkCancellation: true)
        } onCancel: {
            if ["annual", "report", "catalog", "trail", "detail", "live"].contains(arguments.first ?? "")
                && child.process.isRunning {
                child.process.terminate()
            }
        }
        return data
    }
}
