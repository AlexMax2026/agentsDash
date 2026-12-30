import SwiftUI

struct ResourcePorts: View {
    @ObservedObject var store: ResourceStore
    let snapshot: ResourceSnapshot
    @State private var filter = "All"
    @State private var query = ""
    @State private var sort = "Port"
    @State private var ascending = true
    @State private var selected = Set<String>()
    @State private var detail: String?
    @State private var projection = ResourceProjection<ResourceListOrder, [ResourceProcess]>()

    private var visible: [ResourceProcess] {
        snapshot.ports.filter { row in
            let match = filter == "All" || filter == row.kind.label || (filter == "Conflicts" && row.conflict == true)
            return match && row.matches(query)
        }.sorted { a, b in
            let first = sort == "Memory" ? a.mb : a.port ?? 0
            let second = sort == "Memory" ? b.mb : b.port ?? 0
            return ascending ? first < second : first > second
        }
    }

    var body: some View {
        let order = ResourceListOrder(version: store.dataVersion, filter: filter, query: query, sort: sort, ascending: ascending)
        let rows = projection.value(order) { visible }
        let ids = Set(rows.filter(\.selectable).map(\.id))
        let current = rows.first { $0.key == detail } ?? rows.first
        ResourceSplit {
            HStack {
                Segments(items: ["All", "Conflicts", "Ready", "Review", "Protected"], value: $filter)
                Spacer()
                ResourceSearch(prompt: "Search ports", query: $query)
            }.padding(.horizontal, 19).frame(height: 44)
            conflicts
            HStack(spacing: 10) {
                ResourceSelection(targets: ids, selected: $selected, label: "Select visible ready services")
                heading("Port").frame(width: 62, alignment: .leading)
                Text("Service / PID").frame(maxWidth: .infinity, alignment: .leading)
                Text("Project / Agent").frame(maxWidth: .infinity, alignment: .leading)
                heading("Memory").frame(width: 80, alignment: .trailing)
                Text("Status").frame(width: 94)
            }.padding(.horizontal, 19).hintLabel().frame(height: 30)
            Hairline()
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(rows, id: \.key) { row in
                            ResourceRow(item: row, selected: $selected, active: row.key == current?.key, inspect: {
                                detail = row.key
                            }) {
                                HStack(spacing: 3) {
                                    Text(row.port.map(String.init) ?? "—").monospacedDigit()
                                    if row.conflict == true {
                                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold)
                                            .font(.system(size: 11))
                                    }
                                }.frame(width: 62, alignment: .leading)
                                ResourceLabel(title: row.name, detail: row.pid.map { "PID \($0)" } ?? row.tool)
                                ResourceLabel(title: row.project.known, detail: row.owner)
                                Text(resourceSize(row.mb)).monospacedDigit().frame(width: 80, alignment: .trailing)
                                Tag(title: row.kind.label, color: row.kind.tint).frame(width: 94)
                            }.id(row.key)
                        }
                        if rows.isEmpty {
                            ResourceEmpty(name: "ports", filtered: filter != "All" || !query.isEmpty) {
                                query = ""
                                filter = "All"
                            }
                        }
                    }
                }
                .onChange(of: store.focus, initial: true) { _, key in
                    guard let key else { return }
                    query = ""
                    filter = "All"
                    detail = key
                    store.focus = nil
                    scroll.scrollTo(key, anchor: .center)
                }
            }
            ResourceActions(
                store: store, review: .init(.stop, visible: rows, selected: selected, ports: snapshot.ports),
                hint: "Stopping a service closes all its ports.")
        } side: {
            if let current {
                ResourceInspector(store: store, snapshot: snapshot, row: current, listener: true) {}
            } else {
                Note(text: "Select a listener to see details.")
            }
        }
        .onChange(of: ids) { _, targets in selected.formIntersection(targets) }
    }

    private var conflicts: some View {
        let count = snapshot.ports.filter { $0.conflict == true }.count
        return HStack(spacing: 8) {
            if count > 0 {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold)
                Text("Possible port conflicts").fontWeight(.medium)
                Text(countLabel(count, "listener")).hintLabel()
                Spacer()
                ResourceTextButton(title: "Compare") {
                    query = ""
                    filter = "Conflicts"
                    sort = "Port"
                    ascending = true
                    detail = nil
                }
            } else {
                Image(systemName: "checkmark").foregroundStyle(aqua)
                Text("No conflicts detected")
                Spacer()
            }
        }.bar(37)
    }

    private func heading(_ label: String) -> some View {
        Button {
            ascending = sort == label ? !ascending : label == "Port"
            sort = label
        } label: {
            HStack(spacing: 4) {
                Text(label)
                if label == sort { Image(systemName: ascending ? "chevron.up" : "chevron.down") }
            }
        }.buttonStyle(.plain).help("Sort by \(label.lowercased())")
    }
}

struct ResourceInspector: View {
    @ObservedObject var store: ResourceStore
    let snapshot: ResourceSnapshot
    let row: ResourceProcess
    let listener: Bool
    let back: () -> Void

    var body: some View {
        HStack {
            if listener {
                Text("Port \(row.port.map(String.init) ?? "—")").font(.headline)
            } else {
                ResourceTextButton(title: "Top memory users", icon: "chevron.left", action: back)
            }
            Spacer()
            Tag(title: row.kind.label, color: row.kind.tint)
        }
        Hairline()
        HStack {
            Image(systemName: row.symbol).foregroundStyle(row.kind.tint).font(.title2)
            ResourceLabel(title: row.name, detail: row.tool)
        }
        if listener, let address = row.address {
            Text(address).textSelection(.enabled).font(.system(size: 12, design: .monospaced))
            if let url = row.localURL {
                Link(destination: url) { Label(url.absoluteString, systemImage: "arrow.up.right").foregroundStyle(aqua) }
            }
        }
        Text(row.selectable ? "Ready to close" : "Kept open").font(.headline)
        Note(text: row.personal ? "You protected this resource. Removing protection restores the usual safety checks." : row.reason)
        if listener {
            if snapshot.rows.contains(where: { $0.id == row.id }) {
                ResourceTextButton(title: "Show in Processes", icon: "arrow.up.right") {
                    store.open(.processes, focus: row.id)
                }
            }
        } else {
            ForEach(snapshot.ports.filter { $0.id == row.id }, id: \.key) { port in
                ResourceTextButton(title: "Port \(port.port.map(String.init) ?? "—")", icon: "arrow.up.right") {
                    store.open(.ports, focus: port.key)
                }
            }
        }
        if row.kind != .protected || row.personal {
            Button { store.protect(row) } label: {
                Label(row.personal ? "Remove protection" : listener ? "Protect service" : "Protect group", systemImage: "shield")
            }.buttonStyle(GlassCommand()).disabled(store.busy)
        }
        Hairline()
        Pair(name: "Agent", value: row.owner)
        Pair(name: "Project", value: row.project.known)
        Pair(name: "Session", value: row.session.isEmpty ? "Unverified" : row.session)
        Pair(name: "CPU", value: row.cpuLabel)
        Pair(name: "Memory", value: resourceSize(row.mb))
        Pair(name: "Idle", value: row.idleLabel)
        if let device = row.device {
            Pair(name: "Device ID", value: device)
            Pair(name: "State", value: "Booted")
        } else {
            Pair(name: "Process ID", value: row.pid.map(String.init) ?? "—")
            Pair(name: "Helpers", value: number(max(row.count - 1, 0)))
        }
        Note(text: row.selectable ? "Activity is checked again before closing." : "Excluded from manual and automatic cleanup.")
    }
}

extension ResourceProcess {
    var localURL: URL? {
        guard type == "server", let port, (1024...65535).contains(port) else { return nil }
        // Never hand the helper's address string to a URL handler.
        return URL(string: "http://localhost:\(port)")
    }
}
