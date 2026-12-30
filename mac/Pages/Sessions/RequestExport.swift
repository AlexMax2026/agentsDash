import AppKit
import SwiftUI
import UniformTypeIdentifiers

extension AppState {
    // Export every page of the selection, ignoring status and order.
    var requestExportScope: Scope? {
        guard let report = requestReport, report.total.threads > 0, var scope = lastQuery else { return nil }
        scope.log = true
        // The list asks for prices to show costs. An export lists requests without them.
        scope.prices = nil
        scope.state = ""
        scope.sessionOrder = nil
        scope.offset = 0
        return scope
    }
}

// Keep an in-flight export cancellable across navigation.
@MainActor
final class RequestExport: ObservableObject {
    static let shared = RequestExport()
    @Published private(set) var task: Task<Void, Never>?
    @Published private(set) var progress = ""

    func start(_ state: AppState) {
        guard task == nil, let q = state.requestExportScope else { return }
        let dialog = NSSavePanel()
        dialog.allowedContentTypes = [.json]
        dialog.nameFieldStringValue = "agentsDash-requests.json"
        guard dialog.runModal() == .OK, let url = dialog.url else { return }
        save(q, to: url, state)
    }

    func save(_ q: Scope, to url: URL, _ state: AppState) {
        progress = "Finding requests…"
        task = Task {
            defer { task = nil }
            do {
                // A long-running export must not block normal dashboard reads.
                try await Bridge().export(jsonArg(q), to: url) { bytes in
                    Task { @MainActor in
                        self.progress = ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
                    }
                }
            } catch is CancellationError {
                return
            } catch {
                state.problem = error.localizedDescription
            }
        }
    }

    // Returns once the unfinished file is gone.
    func cancel() async {
        task?.cancel()
        await task?.value
    }
}

struct ExportProgress: View {
    @ObservedObject private var export = RequestExport.shared

    var body: some View {
        if let task = export.task {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text(export.progress).hintLabel().monospacedDigit()
                Button("Cancel export") { task.cancel() }.buttonStyle(GlassCommand())
            }.fixedSize()
        }
    }
}
