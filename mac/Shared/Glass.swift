import AppKit
import SwiftUI

struct FloatingGlass: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var solid

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        content
            .foregroundStyle(primaryInk)
            #if AGENTSDASH_CLASSIC
            .background {
                if solid { shape.fill(pane) } else { shape.fill(.regularMaterial) }
            }
            #else
            .background(solid ? pane : .clear, in: shape)
            .glassEffect(solid ? .identity : .regular, in: shape)
            #endif
            .shadow(color: .black.opacity(0.16), radius: 10, y: 5)
    }
}

struct GlassCommand: ButtonStyle {
    var fill: Color?
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    func makeBody(configuration: Configuration) -> some View {
        let fill = enabled ? fill : nil
        configuration.label
            .fontWeight(.medium)
            .foregroundStyle(fill != nil ? .white : enabled ? primaryInk : secondaryInk)
            .padding(.horizontal, 12).padding(.vertical, 5)
            .background(fill ?? .white.opacity(configuration.isPressed ? 0.18 : 0.075), in: Capsule())
            #if AGENTSDASH_CLASSIC
            .background {
                if reduceTransparency { Capsule().fill(pane) } else { Capsule().fill(.thinMaterial) }
            }
            #else
            .glassEffect(reduceTransparency ? .identity : .regular.interactive(), in: .capsule)
            #endif
            .contentShape(Capsule())
    }
}

extension View {
    func prominentCommand() -> some View {
        #if AGENTSDASH_CLASSIC
            buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
        #else
            buttonStyle(.glassProminent)
        #endif
    }
}

struct WindowGlassBackdrop: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .hudWindow
        view.blendingMode = .behindWindow
        view.state = .active
        return view
    }
    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}
