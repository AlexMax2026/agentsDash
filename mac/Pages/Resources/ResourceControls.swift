import SwiftUI

// Keep only the current filter result. Selection, focus and sheet changes redraw
// SwiftUI views but do not change the rows that need sorting.
@MainActor
final class ResourceProjection<Input: Equatable, Output> {
    private var previous: (Input, Output)?

    func value(_ input: Input, build: () -> Output) -> Output {
        if let previous, previous.0 == input { return previous.1 }
        let output = build()
        previous = (input, output)
        return output
    }
}

struct ResourceListOrder: Equatable {
    let version: Int
    let filter, query, sort: String
    let ascending: Bool
    var type = ""
}

func resourceSize(_ mb: Int?) -> String { shortBytes(mb.map { $0 * 1_000_000 }) }

extension ResourceKind {
    var tint: Color {
        switch self {
        case .ready: aqua
        case .review: gold
        case .protected: sky
        }
    }
    var label: String { rawValue.capitalized }
    var groupTitle: String { self == .ready ? "Ready to clean" : self == .review ? "Needs review" : "Protected" }
    static var filters: [String] { ["All"] + allCases.map(\.label) }
}

// Keep the inspector readable at the minimum window width, without stretching it on a large display.
struct ResourceSplit<Main: View, Side: View>: View {
    var sideScrollsItself = false
    @ViewBuilder var main: () -> Main
    @ViewBuilder var side: () -> Side

    var body: some View {
        GeometryReader { geometry in
            HStack(spacing: 0) {
                VStack(spacing: 0, content: main).frame(maxWidth: .infinity, maxHeight: .infinity)
                Hairline(vertical: true)
                Group {
                    if sideScrollsItself {
                        side()
                    } else {
                        ScrollView {
                            VStack(alignment: .leading, spacing: geometry.size.height < 565 ? 7 : 12, content: side)
                                .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 19).padding(.vertical, 12)
                        }
                    }
                }.frame(width: max(290, min(460, geometry.size.width * 0.29)))
                    .background(secondaryInk.opacity(0.04))
            }
        }
    }
}

struct ResourceSearch: View {
    let prompt: String
    @Binding var query: String

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass").foregroundStyle(secondaryInk)
            TextField(prompt, text: $query).textFieldStyle(.plain).accessibilityLabel(prompt)
            if !query.isEmpty {
                Button { query = "" } label: { Image(systemName: "xmark.circle.fill") }
                    .buttonStyle(.plain).accessibilityLabel("Clear search")
            }
        }.font(.system(size: 12)).padding(.horizontal, 9).frame(minWidth: 108, maxWidth: 218, minHeight: 27)
            .background(secondaryInk.opacity(0.09), in: RoundedRectangle(cornerRadius: 8))
    }
}

struct ResourceLabel: View {
    let title, detail: String
    var color = primaryInk

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).fontWeight(.medium).foregroundStyle(color)
            Text(detail).hintLabel()
        }.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading).help([title, detail].joined(separator: "\n"))
    }
}

struct ResourceTextButton: View {
    let title: String
    var icon: String?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                if let icon { Image(systemName: icon) }
                Text(title)
            }.font(.system(size: 12, weight: .medium)).foregroundStyle(aqua).contentShape(Rectangle())
        }.buttonStyle(.plain)
    }
}

struct ResourceSelection: View {
    let targets: Set<String>
    @Binding var selected: Set<String>
    var label = "Select visible ready items"
    var blocked: ResourceKind?

    var body: some View {
        if let blocked {
            Image(systemName: blocked == .review ? "questionmark.circle" : "shield")
                .foregroundStyle(blocked.tint).frame(width: 18).help(blocked.label)
        } else {
            let all = !targets.isEmpty && targets.isSubset(of: selected)
            let some = !targets.isDisjoint(with: selected)
            Button {
                if all { selected.subtract(targets) } else { selected.formUnion(targets) }
            } label: {
                let image = all ? "checkmark.square.fill" : some ? "minus.square.fill" : "square"
                Image(systemName: image).font(.system(size: 15)).foregroundStyle(some ? aqua : secondaryInk)
                    .frame(width: 18, height: 24).contentShape(Rectangle())
            }.buttonStyle(.plain).disabled(targets.isEmpty).help(label).accessibilityLabel(label)
                .accessibilityValue(all ? "Selected" : some ? "Partially selected" : "Not selected")
        }
    }
}

struct ResourceRow<Item: ResourceItem, Content: View>: View {
    @Environment(\.dashboardHeight) private var height
    let item: Item
    @Binding var selected: Set<String>
    let active: Bool
    let inspect: () -> Void
    @ViewBuilder var content: () -> Content

    var body: some View {
        HStack(spacing: 10) {
            ResourceSelection(
                targets: [item.id], selected: $selected, label: "Select \(item.name)",
                blocked: item.selectable ? nil : item.kind)
            Button(action: inspect) {
                HStack(spacing: 10, content: content).frame(maxWidth: .infinity)
                    .frame(height: height <= 820 ? 52 : 58).contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
        }.padding(.horizontal, 19)
            .background(active ? aqua.opacity(0.09) : .clear).modifier(HoverRow())
    }
}

struct ResourceActions: View {
    @ObservedObject var store: ResourceStore
    let review: ResourceReview
    let hint: String
    var postTask: ResourceSnapshot.History?
    var showReady: (() -> Void)?
    @State private var reviewing = false

    var body: some View {
        Hairline()
        HStack(spacing: 13) {
            if let postTask, let showReady {
                ResourceTextButton(title: "Review last task", icon: "checkmark") { reviewing = true }
                    .popover(isPresented: $reviewing) {
                        VStack(alignment: .leading, spacing: 10) {
                            Text(postTask.title).font(.headline)
                            Text(stamp(postTask.time * 1000)).hintLabel()
                            Note(text: postTask.detail)
                            Button("Show ready groups") {
                                reviewing = false
                                showReady()
                            }.buttonStyle(GlassCommand())
                        }.padding(16).frame(width: 290)
                    }
            } else {
                Text(hint).hintLabel().lineLimit(1).help(hint)
            }
            Spacer(minLength: 0)
            Text("\(number(review.rows.count)) selected").hintLabel().fixedSize()
            Text(resourceSize(review.mb)).fontWeight(.semibold).monospacedDigit().fixedSize()
            Button(review.verb + " selected") { store.sheet = .review(review) }
                .buttonStyle(GlassCommand()).disabled(store.busy || review.rows.isEmpty).fixedSize()
        }.bar(49)
    }
}

struct ResourceEmpty: View {
    let name: String
    let filtered: Bool
    let reset: () -> Void
    var body: some View {
        VStack {
            Blank(
                title: filtered ? "No matching \(name)" : "No \(name) found",
                reason: filtered ? "Clear the filters or try another search." : "Choose Scan now to check again.",
                icon: "magnifyingglass")
            if filtered { ResourceTextButton(title: "Show all \(name)", action: reset) }
        }
    }
}
