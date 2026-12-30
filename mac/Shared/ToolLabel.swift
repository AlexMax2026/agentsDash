import SwiftUI

// A quiet control has no outline and gets a soft fill under the pointer.
struct ToolFill: ViewModifier {
    var tint = secondaryInk
    var rest = 0.0
    @State private var over = false

    func body(content: Content) -> some View {
        content.background(tint.opacity(over ? max(rest + 0.06, 0.12) : rest), in: RoundedRectangle(cornerRadius: 7))
            .onHover { over = $0 }
    }
}

extension View {
    func toolLabel(_ tint: Color? = nil) -> some View {
        padding(.horizontal, 8).frame(height: 28).foregroundStyle(tint ?? primaryInk)
            .modifier(ToolFill(tint: tint ?? secondaryInk, rest: tint == nil ? 0 : 0.11)).contentShape(Rectangle())
    }
    func toolMenu() -> some View {
        menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden).fixedSize()
    }
}
