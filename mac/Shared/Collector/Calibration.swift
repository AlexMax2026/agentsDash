import SwiftUI

struct CalibrationProgress: View {
    let status: Calibration
    var compact = false
    private var files: String { "\(number(status.checked)) / \(number(status.found)) files" }

    var body: some View {
        HStack(spacing: 8) {
            switch status.phase {
            case .idle:
                EmptyView()
            case .queued, .discovering:
                ProgressView().controlSize(.small)
                Text(status.phase == .queued ? "Starting calibration…" : "Finding files…")
                if status.found > 0 { Text("\(number(status.found)) found").foregroundStyle(secondaryInk) }
            case .indexing:
                if !compact { Text(status.app.isEmpty ? "Indexing" : agentName(status.app)).fontWeight(.medium) }
                ProgressView(value: Double(status.checked), total: Double(max(1, status.found)))
                    .progressViewStyle(.linear).tint(aqua).frame(width: compact ? 64 : 105)
                    .accessibilityLabel("Calibrating history")
                    .accessibilityValue(files)
                Text("\(status.percent)%").fontWeight(.semibold).foregroundStyle(aqua)
                if !compact { Text(files).foregroundStyle(secondaryInk) }
            case .complete:
                if status.failures > 0 {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold)
                    Text("Finished with \(countLabel(status.failures, "error"))")
                } else {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(aqua)
                    Text(status.found == 0 ? "No files found" : "Calibration complete")
                }
                if !compact && status.found > 0 {
                    let unchanged =
                        status.found == 1 ? "1 file unchanged" : "All \(number(status.found)) files unchanged"
                    Text(status.changed == 0 && status.failures == 0 ? unchanged : files)
                        .foregroundStyle(secondaryInk)
                }
            case .interrupted:
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold)
                Text("Calibration interrupted")
                if !compact && status.found > 0 { Text(files).foregroundStyle(secondaryInk) }
            }
        }.monospacedDigit().font(.system(size: 12)).lineLimit(1)
            .help("This pass checks all supported files. Unchanged files count as checked once discovery finishes.")
    }
}
