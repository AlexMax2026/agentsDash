import SwiftUI

extension ResourceInventory.Item {
    var age: String { days < 0 ? "Unknown" : days == 0 ? "Today" : countLabel(days, "day") + " ago" }
}

private struct StorageType: Identifiable {
    let id, title, icon: String
    let color: Color
    let mb: Int

    init(_ key: String, rows: [ResourceInventory.Item]) {
        id = key
        mb = rows.reduce(0) { $0 + $1.mb }
        (title, icon, color) = switch key {
        case "builds": ("Builds", "wrench.and.screwdriver", aqua)
        case "packages": ("Dependencies", "shippingbox", mauve)
        case "docker": ("Docker", "cube", sky)
        case "work": ("Workspaces", "arrow.triangle.branch", peach)
        case "logs": ("Agent logs", "doc.text", gold)
        case "models": ("Local models", "square.stack.3d.up", secondaryInk)
        default: (key.capitalized, "folder", secondaryInk)
        }
    }
}

struct ResourceStorage: View {
    @ObservedObject var store: ResourceStore
    let inventory: ResourceInventory
    let snapshot: ResourceSnapshot
    @State private var filter = "All"
    @State private var query = ""
    @State private var type = ""
    @State private var sort = "Size"
    @State private var ascending = false
    @State private var selected = Set<String>()
    @State private var detail: String?
    @State private var finding: ResourceInventory.Finding?
    @State private var projection = ResourceProjection<ResourceListOrder, [ResourceInventory.Item]>()
    @State private var breakdown = ResourceProjection<Int, [StorageType]>()

    private var categories: [StorageType] {
        Dictionary(grouping: inventory.rows, by: \.type)
            .map { StorageType($0.key, rows: $0.value) }.sorted { $0.mb > $1.mb }
    }

    private var visible: [ResourceInventory.Item] {
        inventory.rows.filter { item in
            (filter == "All" || item.kind.label == filter) && (type.isEmpty || type == item.type)
                && (query.isEmpty || [item.name, item.project, item.path].contains { $0.localizedCaseInsensitiveContains(query) })
        }.sorted { lhs, rhs in
            let (a, b) = ascending ? (lhs, rhs) : (rhs, lhs)
            switch sort {
            case "Item": return a.name.localizedStandardCompare(b.name) == .orderedAscending
            case "Project": return a.project.localizedStandardCompare(b.project) == .orderedAscending
            case "Age": return a.days < b.days
            default: return a.mb < b.mb
            }
        }
    }

    var body: some View {
        let order = ResourceListOrder(
            version: store.dataVersion, filter: filter, query: query, sort: sort, ascending: ascending, type: type)
        let rows = projection.value(order) { visible }
        let ids = Set(rows.filter(\.selectable).map(\.id))
        let types = breakdown.value(store.dataVersion) { categories }
        ResourceSplit {
            HStack(spacing: 10) {
                Segments(items: ResourceKind.filters, value: $filter)
                Spacer()
                Picker("Category", selection: $type) {
                    Text("All types").tag("")
                    ForEach(types) { category in Text(category.title).tag(category.id) }
                }.labelsHidden().frame(width: 130).controlSize(.small)
                ResourceSearch(prompt: "Search storage", query: $query)
            }.padding(.horizontal, 19).frame(height: 44)
            HStack(spacing: 10) {
                ResourceSelection(targets: ids, selected: $selected)
                heading("Item").frame(maxWidth: .infinity, alignment: .leading)
                heading("Project").frame(width: 103, alignment: .leading)
                heading("Age").frame(width: 87, alignment: .leading)
                Text("Status").frame(width: 92)
                heading("Size").frame(width: 73, alignment: .trailing)
            }.hintLabel().padding(.horizontal, 19).frame(height: 32).background(secondaryInk.opacity(0.045))
            Hairline()
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(rows) { row in
                        ResourceRow(item: row, selected: $selected, active: detail == row.id, inspect: {
                            detail = detail == row.id ? nil : row.id
                        }) {
                            if let category = types.first(where: { $0.id == row.type }) {
                                Image(systemName: category.icon).foregroundStyle(category.color).frame(width: 20)
                            }
                            ResourceLabel(title: row.name, detail: row.path)
                            Text(row.project).lineLimit(1).frame(width: 103, alignment: .leading).help(row.project)
                            Text(row.age).hintLabel().lineLimit(1).frame(width: 87, alignment: .leading)
                            Tag(title: row.kind.label, color: row.kind.tint).frame(width: 92)
                            Text(resourceSize(row.mb)).monospacedDigit().frame(width: 73, alignment: .trailing)
                        }
                    }
                    if rows.isEmpty {
                        ResourceEmpty(name: "items", filtered: filter != "All" || !type.isEmpty || !query.isEmpty) { reset() }
                    }
                }
            }
            ResourceActions(
                store: store, review: .init(.cleanStorage, visible: rows, selected: selected),
                hint: "Logical sizes · Active builds and logs stay protected.")
        } side: {
            if let row = rows.first(where: { $0.id == detail }) {
                details(row)
            } else {
                health(types)
            }
        }
        .onChange(of: ids) { _, targets in selected.formIntersection(targets) }
        .sheet(item: $finding) { item in
            VStack(alignment: .leading, spacing: 14) {
                Text(item.title).font(.title3.bold())
                Pair(name: item.name, value: item.project)
                Text(item.path).textSelection(.enabled)
                Note(text: item.advice)
                Note(text: "This review mark lasts until you quit the app. System settings stay unchanged.")
                HStack {
                    Spacer()
                    Button("Close") { finding = nil }.keyboardShortcut(.cancelAction)
                    Button(store.reviewed.contains(item.id) ? "Mark unreviewed" : "Mark reviewed") {
                        if !store.reviewed.insert(item.id).inserted { store.reviewed.remove(item.id) }
                        finding = nil
                    }.keyboardShortcut(.defaultAction)
                }
            }.padding(20).frame(width: 470).foregroundStyle(primaryInk)
        }
    }

    private func reset() {
        type = ""
        filter = "All"
        query = ""
        detail = nil
    }

    private func heading(_ title: String) -> some View {
        Button {
            ascending = sort == title ? !ascending : title != "Size"
            sort = title
        } label: {
            HStack(spacing: 4) {
                Text(title)
                if sort == title { Image(systemName: ascending ? "chevron.up" : "chevron.down") }
            }
        }.buttonStyle(.plain).help(title == "Age" ? "Days since last modification" : "Sort by \(title.lowercased())")
    }

    @ViewBuilder
    private func details(_ row: ResourceInventory.Item) -> some View {
        HStack {
            ResourceTextButton(title: "Workspace health", icon: "chevron.left") { detail = nil }
            Spacer()
            Tag(title: row.kind.label, color: row.kind.tint)
        }
        Hairline()
        Text(row.name).font(.headline)
        Text(row.path).hintLabel().textSelection(.enabled)
        Pair(name: "Project", value: row.project)
        Pair(name: "Last modified", value: row.age)
        Pair(name: "Logical size", value: resourceSize(row.mb))
        if row.type == "docker" {
            Text("Docker storage").font(.headline)
            ForEach(inventory.rows.filter { $0.type == "docker" }) { item in
                Pair(name: item.name, value: resourceSize(item.mb))
            }
        }
        Text(row.selectable ? "Cleanup preview" : "Retention reason").font(.headline)
        Note(text: row.reason)
    }

    @ViewBuilder
    private func health(_ types: [StorageType]) -> some View {
        let pending = inventory.findings.filter { !store.reviewed.contains($0.id) }.count
        HStack {
            Text("Workspace health").font(.headline)
            Spacer()
            if pending > 0 { Text("\(pending) to review").foregroundStyle(gold) }
        }
        ForEach(inventory.findings) { item in
            let done = store.reviewed.contains(item.id)
            Button { finding = item } label: {
                HStack {
                    Image(systemName: done ? "checkmark" : "exclamationmark.triangle").foregroundStyle(done ? aqua : gold)
                    ResourceLabel(title: item.title, detail: "\(item.name) · \(item.project)")
                    Image(systemName: "chevron.right").hintLabel()
                }.contentShape(Rectangle())
            }.buttonStyle(.plain)
        }
        if inventory.findings.isEmpty { Note(text: "No cloud sync or search indexing findings in this scan.") }
        Hairline()
        Pair(name: "Startup disk", value: "\(resourceSize(inventory.diskFree)) free")
        if let free = inventory.diskFree, let total = inventory.diskTotal, total > 0 {
            let low = free < snapshot.prefs.disk * 1000
            PartsBar(parts: [(low ? gold : sky, Double(total - free)), (highlight, Double(free))]).frame(height: 7)
        }
        ResourceTextButton(title: "Disk alert threshold · \(snapshot.prefs.disk) GB", icon: "arrow.up.right") {
            store.open(.automation)
        }
        ResourceTextButton(title: "iOS runtimes · \(snapshot.mounted)", icon: "iphone") { store.sheet = .runtimes }
        Hairline()
        Text("Storage by type").font(.headline)
        PartsBar(parts: types.map { ($0.color, Double($0.mb)) }).frame(height: 7)
        ForEach(types) { category in
            Button {
                reset()
                type = category.id
            } label: {
                HStack {
                    Image(systemName: category.icon).foregroundStyle(category.color).frame(width: 18)
                    Text(category.title)
                    Spacer()
                    Text(resourceSize(category.mb)).monospacedDigit()
                }.contentShape(Rectangle())
            }.buttonStyle(.plain)
        }
    }
}
