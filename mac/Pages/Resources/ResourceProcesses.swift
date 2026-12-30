import SwiftUI

struct ResourceGroups {
    struct Group: Identifiable {
        let id: [String]
        let label: String
        let rows: [ResourceProcess]
        var tint = secondaryInk
        var mb: Int { rows.reduce(0) { $0 + $1.mb } }
    }
    let groups: [Group]
    let visible: [ResourceProcess]

    init(_ rows: [ResourceProcess], byAgent: Bool, filter: String, query: String, collapsed: Set<[String]>) {
        let matches = rows.filter { (filter == "All" || filter == $0.kind.label) && $0.matches(query) }
            .sorted { $0.mb > $1.mb }
        if byAgent {
            let agents = Dictionary(grouping: matches, by: \.agent)
            var result = [Group]()
            for name in agents.keys.sorted() {
                let items = agents[name] ?? []
                result.append(Group(id: [name], label: name.isEmpty ? "Unassigned" : name, rows: items))
                guard !collapsed.contains([name]) else { continue }
                let projects = Dictionary(grouping: items, by: \.project)
                for project in projects.keys.sorted() {
                    result.append(Group(id: [name, project], label: project.known, rows: projects[project] ?? []))
                }
            }
            groups = result
            visible = groups.filter { $0.id.count == 2 && !collapsed.contains($0.id) }.flatMap(\.rows)
        } else {
            groups = ResourceKind.allCases.compactMap { kind in
                let items = matches.filter { $0.kind == kind }
                return items.isEmpty ? nil : Group(id: [kind.rawValue], label: kind.groupTitle, rows: items, tint: kind.tint)
            }
            visible = matches
        }
    }
}

struct ResourceProcesses: View {
    private struct Grouping: Equatable {
        let version: Int
        let byAgent: Bool
        let filter, query: String
        let collapsed: Set<[String]>
    }
    @ObservedObject var store: ResourceStore
    let snapshot: ResourceSnapshot
    @State private var projection = ResourceProjection<Grouping, ResourceGroups>()
    @State private var grouping = "By status"
    @State private var filter = "All"
    @State private var query = ""
    @State private var selected = Set<String>()
    @State private var collapsed = Set<[String]>()
    @State private var detail: String?
    @Environment(\.dashboardHeight) private var height
    private var byAgent: Bool { grouping == "By agent" }

    private var postTask: ResourceSnapshot.History? {
        guard snapshot.prefs.background, snapshot.prefs.postTask, filter == "All", query.isEmpty else { return nil }
        return snapshot.history.first { $0.title == "Post-task review" }
    }

    var body: some View {
        let input = Grouping(version: store.dataVersion, byAgent: byAgent, filter: filter, query: query, collapsed: collapsed)
        let groups = projection.value(input) {
            ResourceGroups(snapshot.rows, byAgent: byAgent, filter: filter, query: query, collapsed: collapsed)
        }
        let targets = Set(groups.visible.filter(\.selectable).map(\.id))
        let inspected = groups.visible.first { $0.id == detail }
        ResourceSplit(sideScrollsItself: inspected == nil) {
            filters
            columns(targets)
            Hairline()
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(groups.groups) { group in
                            section(group)
                            if !byAgent || (group.id.count == 2 && !collapsed.contains(group.id)) {
                                ForEach(group.rows) { row in
                                    process(row).id(row.id)
                                }
                            }
                        }
                        if groups.groups.isEmpty {
                            ResourceEmpty(name: "resources", filtered: filter != "All" || !query.isEmpty) {
                                reset()
                            }
                        }
                    }
                }
                .onChange(of: store.focus, initial: true) { _, id in
                    guard let id else { return }
                    reset()
                    detail = id
                    store.focus = nil
                    scroll.scrollTo(id, anchor: .center)
                }
            }
            ResourceActions(
                store: store, review: .init(.clean, visible: groups.visible, selected: selected),
                hint: "Only visible, ready groups can be cleaned.", postTask: postTask,
                showReady: {
                    reset()
                    filter = "Ready"
                })
        } side: {
            if let row = inspected {
                ResourceInspector(store: store, snapshot: snapshot, row: row, listener: false) { detail = nil }
            } else {
                ResourceMemory(store: store, snapshot: snapshot) { status, term in
                    reset()
                    filter = status
                    query = term
                }
            }
        }
        .onChange(of: targets) { _, ids in selected.formIntersection(ids) }
    }

    private func reset() {
        filter = "All"
        query = ""
        detail = nil
        collapsed.removeAll()
    }

    private var filters: some View {
        HStack(spacing: 8) {
            Segments(items: ["By status", "By agent"], value: $grouping)
            Segments(items: ResourceKind.filters, value: $filter)
            Spacer(minLength: 0)
            Button { store.sheet = .simulators } label: {
                ViewThatFits(in: .horizontal) {
                    Text("Simulators · \(snapshot.booted) booted").fixedSize()
                    Text("Simulators").fixedSize()
                    Label("\(snapshot.booted)", systemImage: "iphone").fixedSize()
                }
            }.buttonStyle(GlassCommand()).font(.system(size: 12))
                .help("iOS Simulators · \(snapshot.booted) booted").disabled(store.busy)
            ResourceSearch(prompt: "Search", query: $query)
        }.padding(.horizontal, 19).frame(height: 44)
    }

    private func columns(_ targets: Set<String>) -> some View {
        HStack(spacing: 10) {
            ResourceSelection(targets: targets, selected: $selected)
            Text("Resource").frame(maxWidth: .infinity, alignment: .leading)
            Text(byAgent ? "Status / Session" : "Agent / Project").frame(maxWidth: .infinity, alignment: .leading)
            Text("CPU").frame(width: 55, alignment: .trailing)
            Text("Idle").frame(width: 63, alignment: .trailing)
            Text("Memory").frame(width: 76, alignment: .trailing)
        }.padding(.horizontal, 19).frame(height: height <= 820 ? 28 : 32).hintLabel().background(secondaryInk.opacity(0.045))
    }

    private func section(_ group: ResourceGroups.Group) -> some View {
        HStack(spacing: 10) {
            if byAgent {
                Button {
                    if !collapsed.insert(group.id).inserted { collapsed.remove(group.id) }
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: collapsed.contains(group.id) ? "chevron.right" : "chevron.down").frame(width: 16)
                        if group.id.count == 1 && !group.id[0].isEmpty { SessionIcon(app: group.id[0], size: 16) }
                        Text(group.label).lineLimit(1)
                        Text(countLabel(group.rows.count, "group")).hintLabel()
                        Spacer()
                        if group.rows.allSatisfy({ $0.cpu != nil }) {
                            let cpu = group.rows.compactMap(\.cpu).reduce(0, +)
                            Text(cpu.formatted(.number.precision(.fractionLength(0...1))) + "% CPU").hintLabel()
                        }
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain).padding(.leading, group.id.count == 1 ? 0 : 21)
            } else {
                Text(group.label).foregroundStyle(group.tint)
                Text(number(group.rows.count)).hintLabel()
                Spacer()
            }
            Text(resourceSize(group.mb)).monospacedDigit()
        }.font(.system(size: 12, weight: .semibold)).padding(.horizontal, 19).frame(height: 31)
            .background(group.tint.opacity(0.07)).overlay(alignment: .bottom) { Hairline() }
    }

    private func process(_ row: ResourceProcess) -> some View {
        ResourceRow(item: row, selected: $selected, active: detail == row.id, inspect: {
            detail = detail == row.id ? nil : row.id
        }) {
            HStack(spacing: 8) {
                Image(systemName: row.symbol).foregroundStyle(row.kind.tint).frame(width: 20)
                ResourceLabel(title: row.name, detail: row.tool)
            }
            if byAgent {
                ResourceLabel(title: row.kind.groupTitle, detail: row.session.known, color: row.kind.tint)
            } else {
                HStack(spacing: 7) {
                    if !row.agent.isEmpty { SessionIcon(app: row.agent, size: 16) }
                    ResourceLabel(title: row.owner, detail: row.project.known)
                }
            }
            Text(row.cpuLabel).monospacedDigit().frame(width: 55, alignment: .trailing)
            Text(row.idleLabel).monospacedDigit().frame(width: 63, alignment: .trailing)
            Text(resourceSize(row.mb)).monospacedDigit().fontWeight(.medium).frame(width: 76, alignment: .trailing)
        }
    }
}

extension ResourceProcess {
    var owner: String { agent.isEmpty ? "Unassigned" : agent }
    var symbol: String {
        switch type {
        case "browser": "globe"
        case "device": "iphone"
        case "test": "checkmark.diamond"
        case "server": "server.rack"
        case "compiler": "hammer"
        case "watcher": "eye"
        default: "terminal"
        }
    }
}
