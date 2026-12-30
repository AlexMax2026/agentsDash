import SwiftUI

// The values under the pointer. Charts change it without drawing the page again.
@MainActor
final class HoverTip: ObservableObject {
    static let space = "tip"
    struct Row: Equatable {
        let name, value: String
        var swatch: Color?
        var valueColor: Color?
    }
    struct Content: Equatable {
        let title: String
        let rows: [Row]
        let note: String?
        let compact: Bool
        init(_ title: String, _ rows: [(String, String)], note: String? = nil, compact: Bool = false) {
            self.init(title, rows: rows.map { Row(name: $0, value: $1) }, note: note, compact: compact)
        }
        init(_ title: String, rows: [Row], note: String? = nil, compact: Bool = false) {
            self.title = title
            self.rows = rows
            self.note = note
            self.compact = compact
        }
    }
    @Published fileprivate var content: Content?
    @Published fileprivate var point = CGPoint.zero

    func show(_ content: Content?, at point: CGPoint) {
        if self.content != content { self.content = content }
        if content != nil { self.point = point }
    }
    func hide() { if content != nil { content = nil } }
}

struct HoverTipLayer: View {
    @ObservedObject var tip: HoverTip
    @State private var size = CGSize.zero

    var body: some View {
        GeometryReader { page in
            if let content = tip.content {
                HoverTipPanel(content: content)
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
                    .offset(x: place(tip.point.x, size.width, in: page.size.width),
                            y: place(tip.point.y, size.height, in: page.size.height))
            }
        }.allowsHitTesting(false).accessibilityHidden(true)
    }

    private func place(_ point: CGFloat, _ length: CGFloat, in room: CGFloat) -> CGFloat {
        let after = point + 14
        return after + length + 8 <= room ? after : max(8, point - 14 - length)
    }
}

// Measure the height at the final width so wrapped values stay inside the glass.
private struct TipLayout: Layout {
    let minWidth, maxWidth: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let content = subviews.first else { return .zero }
        let width = min(maxWidth, max(minWidth, content.sizeThatFits(.unspecified).width))
        let height = content.sizeThatFits(ProposedViewSize(width: width, height: nil)).height
        return CGSize(width: width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

struct HoverTipStyle: ViewModifier {
    var minWidth: CGFloat = 0
    let maxWidth: CGFloat
    @Environment(\.accessibilityReduceMotion) private var still

    func body(content: Content) -> some View {
        TipLayout(minWidth: minWidth, maxWidth: maxWidth) {
            content.font(.system(size: 12)).monospacedDigit()
                .padding(.horizontal, 12).padding(.top, 9).padding(.bottom, 10)
        }
        .modifier(FloatingGlass())
        .transition(still ? .identity : .asymmetric(
            insertion: .opacity.combined(with: .scale(scale: 0.98)).animation(.easeOut(duration: 0.12)),
            removal: .identity))
    }
}

struct HoverTipPanel: View {
    let content: HoverTip.Content

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(content.title).font(.system(size: 13, weight: .semibold)).lineLimit(2).padding(.bottom, 2)
            ForEach(content.rows.indices, id: \.self) { i in
                let row = content.rows[i]
                if i > 0 && row.swatch == nil && content.rows[i - 1].swatch != nil {
                    Divider().padding(.vertical, 2)
                }
                HStack(spacing: 0) {
                    if let color = row.swatch {
                        Capsule().fill(color).frame(width: 11, height: 3).padding(.trailing, 6)
                    }
                    Text(row.name).foregroundStyle(floatingLabel)
                    Spacer(minLength: 18)
                    Text(row.value).fontWeight(.semibold).foregroundStyle(row.valueColor ?? primaryInk)
                        .multilineTextAlignment(.trailing)
                }
            }
            if let note = content.note { Text(note).foregroundStyle(floatingLabel) }
        }
        .modifier(content.compact ? HoverTipStyle(maxWidth: 240) : HoverTipStyle(minWidth: 194, maxWidth: 322))
    }
}

extension View {
    func tip(_ tip: HoverTip, _ content: @escaping () -> HoverTip.Content) -> some View {
        onContinuousHover(coordinateSpace: .named(HoverTip.space)) { phase in
            if case .active(let point) = phase { tip.show(content(), at: point) } else { tip.hide() }
        }
    }
}
