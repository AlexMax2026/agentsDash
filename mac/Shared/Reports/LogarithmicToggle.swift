import SwiftUI

struct LogarithmicToggle: View {
    @Binding var on: Bool

    var body: some View {
        Button { on.toggle() } label: {
            Text("Log").font(.system(size: 12, weight: .semibold))
                .foregroundStyle(on ? aqua : secondaryInk)
                .fixedSize().padding(.horizontal, 8).frame(height: 23)
                .background {
                    if on {
                        RoundedRectangle(cornerRadius: 6).fill(highlight)
                            .overlay(RoundedRectangle(cornerRadius: 6).stroke(line))
                    }
                }.contentShape(Rectangle())
        }.buttonStyle(.plain).padding(2)
            .background(secondaryInk.opacity(0.10), in: RoundedRectangle(cornerRadius: 8))
            .accessibilityLabel("Logarithmic Y-axis").accessibilityAddTraits(on ? .isSelected : [])
            .help("Logarithmic Y-axis. Zero stays on the baseline. Hover to see the original rate.")
    }
}
