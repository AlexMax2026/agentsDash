import SwiftUI

func statusTint(_ name: String) -> Color {
    switch name {
    case "Aborted", "Error": danger
    case "Approval", "Decision": mauve
    case "Command", "Tool call", "Execution": peach
    case "Usage", "Reply": mauve
    case "Complete": secondaryInk
    default: aqua
    }
}

func stateTint(_ state: String) -> Color {
    switch state {
    case "Attention": gold
    case "Ready for input": aqua
    case "Working": primaryInk
    case "Ended in error": danger
    default: secondaryInk
    }
}

struct Hairline: View {
    var vertical = false
    var body: some View {
        if vertical { Rectangle().fill(line).frame(width: 0.7) } else { Rectangle().fill(line).frame(height: 0.7) }
    }
}
struct Segments: View {
    @Environment(\.dashboardToolbar) private var toolbar
    @Environment(\.dashboardWidth) private var width
    @Environment(\.colorScheme) private var scheme
    let items: [String]
    @Binding var value: String
    var title: (String) -> String = { $0 }
    var body: some View {
        HStack(spacing: 1) {
            ForEach(items, id: \.self) { item in
                Button {
                    value = item
                } label: {
                    Text(title(item)).font(.system(size: 12, weight: item == value ? .semibold : .medium)).foregroundStyle(
                        item == value ? primaryInk : secondaryInk
                    )
                    .lineLimit(1).fixedSize().padding(.horizontal, toolbar ? (width < 1110 ? 9 : 12) : 10).frame(height: toolbar ? 22 : 23)
                    .background {
                        if item == value {
                            RoundedRectangle(cornerRadius: 6).fill(toolbar && scheme == .light ? Color.white : highlight).overlay(
                                RoundedRectangle(cornerRadius: 6).stroke(line))
                        }
                    }
                    .contentShape(Rectangle())
                }.buttonStyle(.plain).accessibilityAddTraits(item == value ? .isSelected : [])
            }
        }.padding(toolbar ? 3 : 2).background(secondaryInk.opacity(0.10), in: RoundedRectangle(cornerRadius: toolbar ? 9 : 8))
            .accessibilityElement(children: .contain)
    }
}
struct Glyph: View {
    let name: String
    let label: String
    var color: Color = primaryInk
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            Image(systemName: name).font(.system(size: 15, weight: .medium)).frame(width: 26, height: 26)
                .foregroundStyle(color).contentShape(Rectangle())
        }
        .buttonStyle(.plain).help(label).accessibilityLabel(label)
    }
}
struct Tag: View {
    let title: String
    var color: Color = aqua
    var body: some View {
        HStack(spacing: 5) {
            Circle().fill(color).frame(width: 6, height: 6)
            Text(title).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(color)
        }
        .padding(.horizontal, 8).padding(.vertical, 4).background(color.opacity(0.10), in: Capsule()).fixedSize()
    }
}
struct Caption: View {
    let name: String
    let icon: String
    var count: Int?
    var body: some View {
        HStack(spacing: 7) {
            Image(systemName: icon).font(.system(size: 14))
            Text(name).font(.system(size: 14, weight: .semibold))
            if let count {
                Text(number(count)).monospacedDigit().font(.system(size: 12, weight: .semibold)).foregroundStyle(aqua)
                    .padding(.horizontal, 7).padding(.vertical, 3).background(aqua.opacity(0.1), in: Capsule())
            }
        }.fixedSize()
    }
}
struct Note: View {
    let text: String
    var body: some View {
        Text(text).font(.system(size: 12)).foregroundStyle(secondaryInk).fixedSize(horizontal: false, vertical: true)
    }
}
struct Blank: View {
    let title: String
    let reason: String
    var icon = "waveform.path.ecg"
    var compact = false
    var body: some View {
        VStack(spacing: compact ? 5 : 9) {
            Image(systemName: icon).font(.system(size: compact ? 18 : 24)).foregroundStyle(secondaryInk)
            Text(title).font(.headline)
            Note(text: reason).multilineTextAlignment(.center).frame(maxWidth: 525)
        }.padding(compact ? 8 : 26).frame(maxWidth: .infinity)
    }
}
struct Pair: View {
    let name: String
    let value: String
    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(name).foregroundStyle(secondaryInk)
            Spacer(minLength: 10)
            Text(value).monospacedDigit().multilineTextAlignment(.trailing).textSelection(.enabled)
        }
    }
}
struct Pager: View {
    @ObservedObject var m: AppState
    let count: Int
    var displayedOffset: Int?
    var body: some View {
        let offset = displayedOffset ?? m.query.offset
        if count > 60 {
            HStack(spacing: 16) {
                if offset > 0 { Button("Previous") { m.changePage(-60) }.buttonStyle(GlassCommand()) }
                Text("\(offset+1) – \(min(count,offset+60)) of \(number(count))").monospacedDigit()
                if offset + 60 < count { Button("Next") { m.changePage(60) }.buttonStyle(GlassCommand()) }
            }.frame(maxWidth: .infinity).padding(12)
        }
    }
}
struct HoverRow: ViewModifier {
    var edge = Alignment.bottom
    @State private var over = false
    func body(content: Content) -> some View {
        content.background(over ? secondaryInk.opacity(0.09) : .clear).onHover { over = $0 }
            .overlay(alignment: edge) { Hairline() }
    }
}
// Keeps small segments visible with a floor width while scaling the remaining space proportionally.
struct PartsBar: View {
    let parts: [(color: Color, value: Double)]
    var floor: CGFloat = 4

    var body: some View {
        let shown = parts.filter { $0.value > 0 }
        let total = shown.reduce(0) { $0 + $1.value }
        GeometryReader { geo in
            let free = max(0, geo.size.width - CGFloat(max(0, shown.count - 1)) * 2 - CGFloat(shown.count) * floor)
            HStack(spacing: 2) {
                ForEach(shown.indices, id: \.self) { i in
                    RoundedRectangle(cornerRadius: 2).fill(shown[i].color)
                        .frame(width: floor + free * shown[i].value / total)
                }
            }
        }.accessibilityHidden(true)
    }
}
extension View {
    func bar(_ height: CGFloat = 44) -> some View {
        self.padding(.horizontal, 19).frame(maxWidth: .infinity).frame(height: height).background(
            secondaryInk.opacity(0.055))
    }
    func hintLabel() -> some View {
        self.font(.system(size: 12)).foregroundStyle(secondaryInk)
    }
}
