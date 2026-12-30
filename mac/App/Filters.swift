import SwiftUI

extension AppState {
    var filterValues: [String] {
        let query = query
        var values = [
            agentName(query.app), query.project, ModelFamily.shortName(query.model),
            query.window.isEmpty ? "" : "Window " + query.window, query.content, query.direction,
        ]
        if filtersGateway { values += [gatewayFields.model, gatewayFields.session] }
        return values.filter { !$0.isEmpty }
    }
    var filtersGateway: Bool { isNetwork && view.networkTab == "Gateway traffic" }
}

struct AppFilter: View {
    @ObservedObject var m: AppState

    var body: some View {
        Segments(
            items: [""] + agentApps,
            value: Binding(get: { m.query.app }, set: { m.selectFilter(\.app, $0) }),
            title: { $0.isEmpty ? "All" : agentName($0) })
            .accessibilityElement(children: .contain).accessibilityLabel("Agent")
    }
}

enum CatalogField: String {
    case project = "Project", model = "Model", window = "Window"

    var key: WritableKeyPath<Scope, String> {
        switch self {
        case .project: \.project
        case .model: \.model
        case .window: \.window
        }
    }

    func items(_ rows: [OptionRow], for scope: Scope) -> [String] {
        var values = Set([scope[keyPath: key]])
        for row in rows where scope.app.isEmpty || row.app == scope.app {
            if self != .project && !scope.project.isEmpty && scope.project != row.project { continue }
            switch self {
            case .project: values.insert(row.project)
            case .model: values.insert(row.model)
            case .window: values.insert(row.window)
            }
        }
        values.remove("")
        return values.sorted()
    }

    func title(_ item: String) -> String { self == .model ? ModelFamily.shortName(item) : item }

    func matches(_ item: String, _ term: String) -> Bool {
        term.isEmpty || [item, title(item)].contains { $0.localizedCaseInsensitiveContains(term) }
    }
}

private extension View {
    func pickerLabel(selected: Bool) -> some View {
        foregroundStyle(selected ? aqua : primaryInk)
            .padding(.horizontal, 10).frame(maxWidth: .infinity, minHeight: 27)
            .background(secondaryInk.opacity(0.10), in: RoundedRectangle(cornerRadius: 8))
            .contentShape(Rectangle())
    }
}

private struct CatalogPicker: View {
    @ObservedObject var m: AppState
    let field: CatalogField
    @State private var open = false
    @State private var term = ""
    @State private var items: [String]?
    private var selected: String { m.query[keyPath: field.key] }
    private var all: String { "All " + field.rawValue.lowercased() + "s" }

    var body: some View {
        Button {
            term = ""
            items = nil
            open = true
        } label: {
            HStack(spacing: 6) {
                if field == .model && !selected.isEmpty {
                    ModelName(id: selected)
                } else {
                    Text(selected.isEmpty ? all : selected).lineLimit(1).truncationMode(.middle)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.down").font(.system(size: 11))
            }.pickerLabel(selected: !selected.isEmpty)
        }.buttonStyle(.plain)
            .accessibilityLabel(field.rawValue).accessibilityValue(selected.isEmpty ? all : selected)
            .help(selected.isEmpty ? all : field.rawValue + " · " + selected)
            .popover(isPresented: $open) {
                VStack(spacing: 6) {
                    TextField("Find a " + field.rawValue.lowercased(), text: $term)
                    option("")
                    Hairline()
                    if let items {
                        let matches = items.filter { field.matches($0, term) }
                        if matches.isEmpty {
                            Text(items.isEmpty && field == .window ? "No window ID reported" : "No matches")
                                .hintLabel().padding(10)
                        } else {
                            ScrollView {
                                LazyVStack(spacing: 0) {
                                    ForEach(matches, id: \.self) { option($0) }
                                }
                            }.frame(height: CGFloat(min(matches.count, 9)) * 30)
                        }
                    } else {
                        ProgressView().controlSize(.small).padding(10)
                    }
                }.padding(12).frame(width: 330)
                    .task {
                        await m.catalog()
                        if !Task.isCancelled { items = field.items(m.options, for: m.query) }
                    }
            }
    }

    private func option(_ item: String) -> some View {
        Button {
            open = false
            m.selectFilter(field.key, item)
        } label: {
            HStack {
                if field == .model && !item.isEmpty {
                    ModelName(id: item).layoutPriority(1)
                    Spacer()
                    // The filter matches one exact ID, so show it beside the short name.
                    if field.title(item) != item { Text(verbatim: item).hintLabel().lineLimit(1).truncationMode(.middle) }
                } else {
                    Text(verbatim: item.isEmpty ? all : item).lineLimit(1).truncationMode(.middle)
                    Spacer()
                }
                if item == selected { Image(systemName: "checkmark").foregroundStyle(aqua) }
            }.padding(.horizontal, 6).frame(height: 30).contentShape(Rectangle())
        }.buttonStyle(.plain).modifier(HoverRow()).help(item.isEmpty ? all : item)
    }
}

private struct ContentPicker: View {
    @ObservedObject var m: AppState
    private var selected: String { m.query.content }

    var body: some View {
        Menu {
            Picker("Content", selection: Binding(get: { selected }, set: { m.selectFilter(\.content, $0) })) {
                Text("All content").tag("")
                ForEach(ContentClass.allCases, id: \.rawValue) { Text($0.rawValue).tag($0.rawValue) }
            }.pickerStyle(.inline).labelsHidden()
        } label: {
            HStack(spacing: 6) {
                Text(selected.isEmpty ? "All content" : selected)
                Spacer(minLength: 0)
                Image(systemName: "chevron.down").font(.system(size: 11))
            }.pickerLabel(selected: !selected.isEmpty)
        }.menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden)
            .accessibilityLabel("Content").accessibilityValue(selected.isEmpty ? "All content" : selected)
    }
}

struct FilterPanel: View {
    @ObservedObject var m: AppState
    static let width: CGFloat = 400, names: CGFloat = 62, gap: CGFloat = 12

    var body: some View {
        let live = m.view.page.hasLiveFilters
        VStack(alignment: .leading, spacing: 14) {
            row("Agent") { AppFilter(m: m) }
            if m.filtersGateway {
                row("Model") { exact("Exact model ID", text: $m.gatewayFields.model) }
                row("Session") { exact("Exact session ID", text: $m.gatewayFields.session) }
            } else if !m.isNetwork {
                row("Project") { CatalogPicker(m: m, field: .project) }
                if m.page != .model { row("Model") { CatalogPicker(m: m, field: .model) } }
            }
            if live {
                Hairline()
                row("Window") { CatalogPicker(m: m, field: .window) }
                row("Content") { ContentPicker(m: m) }
                row("Direction") {
                    Segments(
                        items: ["Both", "Sent", "Received"],
                        value: Binding(
                            get: { m.query.direction.isEmpty ? "Both" : m.query.direction },
                            set: { m.selectFilter(\.direction, $0 == "Both" ? "" : $0) }))
                }
            }
            HStack(alignment: .top, spacing: 12) {
                Text(live ? "Content and direction filter logged bytes. Linked requests keep all tokens."
                    : "Applies to this page only.")
                    .hintLabel().fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
                if !m.filterValues.isEmpty {
                    Button("Clear") { m.clearFilters() }.buttonStyle(.plain).foregroundStyle(aqua).fixedSize()
                }
            }
        }.font(.system(size: 12.5, weight: .medium)).foregroundStyle(primaryInk).padding(16).frame(width: Self.width)
    }

    private func row(_ title: String, @ViewBuilder _ control: () -> some View) -> some View {
        HStack(spacing: Self.gap) {
            Text(title).foregroundStyle(secondaryInk).frame(width: Self.names, alignment: .leading)
            control()
            Spacer(minLength: 0)
        }
    }

    private func exact(_ prompt: String, text: Binding<String>) -> some View {
        TextField(prompt, text: text).textFieldStyle(.roundedBorder)
    }
}
