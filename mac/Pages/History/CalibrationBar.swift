import SwiftUI

struct CalibrationBar: View {
    @Environment(\.dashboardHeight) private var height
    @ObservedObject var m: AppState
    let sources: [Source]
    @State private var showing = false
    var body: some View {
        let total = sources.reduce(0) { $0 + $1.discovered }
        let complete = sources.reduce(0) { $0 + $1.indexed }
        let retained = sources.reduce(0) { $0 + $1.retained }
        let errors = sources.reduce(0) { $0 + $1.failures + $1.skipped + $1.vaultGaps }
        HStack(spacing: 12) {
            Button {
                showing.toggle()
            } label: {
                Label(sources.contains { $0.origin?.here == false } ? "Source coverage" : "Local index", systemImage: "externaldrive").fontWeight(.medium)
                Image(systemName: "chevron.down").font(.system(size: 11))
            }.buttonStyle(.plain)
                .popover(isPresented: $showing) {
                    VStack(alignment: .leading, spacing: 12) {
                        Caption(name: "Source coverage", icon: "folder")
                        if let status = m.calibration { CalibrationProgress(status: status) }
                        ForEach(sources) { s in
                            HStack {
                                let name = s.name(among: sources)
                                Text(name).lineLimit(1).frame(width: 105, alignment: .leading).help(name)
                                Text("\(number(s.indexed)) / \(number(s.discovered))").monospacedDigit()
                                Spacer()
                                Text("\(s.failures) failed  ·  \(s.skipped) skipped").hintLabel()
                                Tag(
                                    title: s.vaultGaps > 0 ? "Capture gaps" : s.status,
                                    color: s.vaultGaps > 0 ? gold : aqua)
                            }
                        }
                        Hairline()
                        Note(
                            text:
                                "Counts cover all supported files, including archives. Retained paths are missing from the latest scan. Rechecking never adds a second copy of an identified response."
                        )
                    }.padding(18).frame(width: 510)
                }
            if let status = m.calibration {
                CalibrationProgress(status: status)
            } else {
                if total > 0 && complete < total {
                    ProgressView(value: Double(complete), total: Double(total)).frame(width: 88).tint(aqua)
                }
                Text("\(number(complete)) / \(number(total)) files indexed").hintLabel().monospacedDigit()
                if retained > 0 { Text("\(number(retained)) retained").foregroundStyle(mauve) }
                if errors > 0 { Text("Check sources").foregroundStyle(gold) }
            }
            Spacer()
            if let last = sources.compactMap(\.scanned).max(),
                m.calibration == nil && retained == 0 && errors == 0 && complete == total
            {
                Text("Last scan  " + clockTime(last)).hintLabel()
            }
            Button {
                m.openCalibration()
            } label: {
                Label(m.calibrating ? "View progress" : "View calibration", systemImage: "arrow.up.right")
            }.buttonStyle(GlassCommand(fill: m.calibrationDue && !m.calibrating ? attention : nil))
                .help("Review log sources and calibration in Settings.")
        }.font(.system(size: 12)).bar(height < 820 ? 34 : 40)
    }
}
