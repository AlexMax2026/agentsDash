import SwiftUI

struct UpdatedButton: View {
    let time: Int
    var label = "Updated"
    let refresh: () -> Void

    var body: some View {
        Button(action: refresh) {
            Label(label + " " + clockTime(time), systemImage: "arrow.clockwise").monospacedDigit()
                .foregroundStyle(secondaryInk).contentShape(Rectangle())
        }.buttonStyle(.plain).help("Refresh now  ⌘R")
    }
}

// Beside that time when a later read failed. The numbers on screen stay.
struct RefreshIssue: View {
    let reason: String?

    var body: some View {
        if let reason {
            Label("Could not refresh", systemImage: "exclamationmark.triangle.fill").foregroundStyle(gold).fixedSize()
                .help(reason)
        }
    }
}
