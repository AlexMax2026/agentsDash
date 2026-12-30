import SwiftUI

// Over a report that does not answer the current selection, with the reason when its read failed.
struct ReportStatus: View {
    let issue: String?
    let previous: Bool

    var body: some View {
        if previous || issue != nil {
            HStack(spacing: 12) {
                if previous {
                    Label("Showing previous results", systemImage: "clock.arrow.circlepath")
                        .foregroundStyle(gold).fixedSize()
                }
                if let issue { Text(issue).foregroundStyle(danger) }
                Spacer(minLength: 0)
            }.font(.system(size: 12)).lineLimit(1).bar(32)
            Hairline()
        }
    }
}

// Instead of a report, while the page has none to keep.
struct UnreadIndex: View {
    let reason: String

    var body: some View {
        Blank(title: "Could not read the local index", reason: reason, icon: "exclamationmark.triangle")
            .frame(maxHeight: .infinity)
    }
}
