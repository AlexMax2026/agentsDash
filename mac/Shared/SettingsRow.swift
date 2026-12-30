import SwiftUI

extension EnvironmentValues {
    @Entry var settingsHeight: CGFloat = 515
    @Entry var settingsRequest: SettingsRoute? = nil
}

struct SettingsRow<Control: View>: View {
    @Environment(\.settingsHeight) private var height
    let title: String
    let note: String
    let anchor: String
    let control: Control
    init(_ title: String, _ note: String, anchor: String? = nil, @ViewBuilder control: () -> Control) {
        self.title = title
        self.note = note
        self.anchor = anchor ?? title
        self.control = control()
    }

    var body: some View {
        HStack(spacing: 18) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title).fontWeight(.semibold)
                if !note.isEmpty { Note(text: note) }
            }.frame(maxWidth: 540, alignment: .leading)
            Spacer(minLength: 0)
            control
        }
        .padding(.vertical, min(16, max(8, 0.0142 * height)))
        .frame(minHeight: min(72, max(56, 40 + 0.03 * height)))
        .settingAnchor(anchor)
    }
}

private struct LocatedSetting: ViewModifier {
    @Environment(\.settingsRequest) private var request
    @State private var highlighted = false
    let name: String

    func body(content: Content) -> some View {
        content.id(name)
            .background(highlighted ? aqua.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: 7))
            .task(id: request) {
                highlighted = name == request?.target
                if highlighted {
                    do { try await Task.sleep(for: .milliseconds(650)) } catch { return }
                    withAnimation(.easeOut(duration: 0.7)) { highlighted = false }
                }
            }
    }
}

extension View {
    func settingAnchor(_ name: String) -> some View { modifier(LocatedSetting(name: name)) }
}
