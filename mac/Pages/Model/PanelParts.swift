import SwiftUI

struct PanelHead: View {
    @Environment(\.dashboardHeight) private var height
    let title: String
    var hint = ""
    @ObservedObject var m: AppState

    var body: some View {
        HStack(spacing: 9) {
            Text(title).font(.system(size: 14, weight: .semibold)).fixedSize()
            Text(hint).hintLabel().lineLimit(1)
            Spacer(minLength: 0)
            Glyph(name: "xmark", label: "Close  Esc", color: secondaryInk) { m.view.models.picked = [] }
                .keyboardShortcut(.cancelAction)
        }.padding(.leading, 19).padding(.trailing, 12).frame(height: height < 690 ? 40 : 44)
    }
}

struct PanelSection<Content: View>: View {
    @Environment(\.dashboardHeight) private var height
    let title: String
    var note = ""
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: height < 690 ? 6 : 9) {
            HStack(spacing: 10) {
                Text(title).font(.system(size: 13, weight: .semibold))
                Spacer(minLength: 0)
                Text(note).foregroundStyle(secondaryInk)
            }.lineLimit(1)
            content
        }.padding(.horizontal, 19).padding(.vertical, height < 690 ? 9 : 12)
    }
}

struct PanelFigure: View {
    let name, value, help: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name).foregroundStyle(secondaryInk)
            Text(value).font(.system(size: 18, weight: .semibold))
        }.lineLimit(1).fixedSize().help(help)
    }
}

struct PartsKey: View {
    let parts: [(name: String, value: String, color: Color, help: String)]

    var body: some View {
        Grid(horizontalSpacing: 24, verticalSpacing: 6) {
            ForEach(Array(stride(from: 0, to: parts.count, by: 2)), id: \.self) { first in
                GridRow {
                    ForEach(first..<min(first + 2, parts.count), id: \.self) { i in
                        HStack(spacing: 6) {
                            Circle().fill(parts[i].color).frame(width: 8, height: 8)
                            Text(parts[i].name).foregroundStyle(secondaryInk)
                            Spacer(minLength: 0)
                            Text(parts[i].value)
                        }.help(parts[i].help)
                    }
                }
            }
        }
    }
}

struct TokenMakeup: View {
    let reads, writes, new, output: Int?
    let tone: SeriesTone
    let missing: String

    var body: some View {
        let parts = [
            ("Cache reads", reads, tone.heat(4)), ("Cache writes", writes, tone.heat(2)),
            ("New input", new, tone.heat(5)), ("Output", output, tone.heat(6)),
        ]
        PartsBar(parts: parts.map { ($0.2, Double($0.1 ?? 0)) }).frame(height: 8)
        PartsKey(parts: parts.map { name, value, color in
            (name, compact(value), color, value.map { number($0) + " tokens" } ?? missing)
        })
    }
}
