import Foundation

extension AppState {
    func updateCapture(_ op: String, _ data: some Encodable = NoPayload()) async {
        do {
            try await host.send(op, data)
            captureError = nil
            refresh()
        } catch {
            captureError =
                op == "decide"
                ? "Decision expired or already recorded." : "Cannot update capture. Check the collector and limits."
        }
    }
}
