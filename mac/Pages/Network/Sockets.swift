import SwiftUI

struct SocketRow: Decodable, Equatable, Sendable {
    let app, process, address, transport: String
    let pid, port: Int
    let sent, received: Int?
}

extension AppState {
    func loadSockets(for key: Int) async {
        do {
            let rows = try await Bridge.shared.fetch([SocketRow].self, ["network"])
            guard !Task.isCancelled, key == revision else { return }
            if sockets != rows { sockets = rows }
            if networkError { networkError = false }
        } catch {
            guard !Task.isCancelled, key == revision else { return }
            if !sockets.isEmpty { sockets = [] }
            if !networkError { networkError = true }
        }
    }
}

struct SocketsView: View {
    @ObservedObject var m: AppState
    @Environment(\.dashboardHeight) private var height
    @Environment(\.dashboardWidth) private var width
    @State private var copied = ""
    var visible: [SocketRow] {
        let scope = m.query
        let term = scope.search.trimmingCharacters(in: .whitespacesAndNewlines)
        return m.sockets.filter { r in
            (scope.app.isEmpty || r.app == scope.app)
                && (term.isEmpty
                    || "\(r.app) \(agentName(r.app)) \(r.process) \(r.pid) \(r.address) \(r.port) \(r.transport)"
                        .localizedCaseInsensitiveContains(term))
        }.sorted { a, b in
            m.view.socketOrder == "Sent" ? (a.sent ?? -1) > (b.sent ?? -1) : (a.received ?? -1) > (b.received ?? -1)
        }
    }
    var body: some View {
        let rows = visible
        let unit = (width - 38 - 84 - 28) / 7.65
        VStack(spacing: 0) {
            HStack {
                Caption(name: "Remote connections", icon: "globe", count: rows.count)
                Spacer()
                Text("Sort by").hintLabel()
                Segments(items: ["Received", "Sent"], value: $m.view.socketOrder)
            }.bar()
            HStack(spacing: 0) {
                summary("Processes", String(Set(rows.map(\.pid)).count), primaryInk)
                Hairline(vertical: true)
                summary("Remote IPs", String(Set(rows.map(\.address)).count), primaryInk)
                Hairline(vertical: true)
                summary("↑ Sent", total(rows.map(\.sent)), aqua)
                Hairline(vertical: true)
                summary("↓ Received", total(rows.map(\.received)), peach)
            }.frame(height: height <= 820 ? 54 : 68)
            Hairline()
            LazyVStack(spacing: 0, pinnedViews: [.sectionHeaders]) {
                Section {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, s in
                        HStack(spacing: 12) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(agentName(s.app)).fontWeight(.semibold)
                                Text(s.process).hintLabel()
                            }.frame(width: 1.35 * unit, alignment: .leading)
                            Text(String(s.pid)).frame(width: 0.8 * unit, alignment: .leading)
                            Text(s.address).font(.system(size: 12, design: .monospaced)).textSelection(.enabled).frame(
                                maxWidth: .infinity, alignment: .leading)
                            Text(String(s.port)).frame(width: 0.6 * unit, alignment: .trailing)
                            Text(s.transport).frame(width: unit)
                            Text(shortBytes(s.sent)).frame(width: max(100, unit), alignment: .trailing)
                            Text(shortBytes(s.received)).frame(width: max(100, unit), alignment: .trailing)
                            Glyph(name: copied == s.address ? "checkmark" : "doc.on.doc", label: "Copy IP") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(s.address, forType: .string)
                                copied = s.address
                            }.frame(width: 28)
                        }.monospacedDigit().padding(.horizontal, 19).frame(minHeight: height <= 820 ? 43 : 48).modifier(HoverRow())
                    }
                } header: {
                    HStack(spacing: 12) {
                        Text("Agent").frame(width: 1.35 * unit, alignment: .leading)
                        Text("PID").frame(width: 0.8 * unit, alignment: .leading)
                        Text("Remote IP").frame(maxWidth: .infinity, alignment: .leading)
                        Text("Port").frame(width: 0.6 * unit, alignment: .trailing)
                        Text("Protocol").frame(width: unit)
                        Text("↑ Sent").frame(width: max(100, unit), alignment: .trailing)
                        Text("↓ Received").frame(width: max(100, unit), alignment: .trailing)
                        Color.clear.frame(width: 28)
                    }.hintLabel().bar(32).background(pane)
                }
            }
            if rows.isEmpty {
                Blank(
                    title: m.networkError ? "Socket counters unavailable" : "No matching connections",
                    reason: m.networkError
                        ? "macOS could not return process counters. Refresh to retry."
                        : "Open an agent or clear the process and address filters.", icon: "network")
            }
            Note(
                text:
                    "Processes matched by name. Counters cover visible sockets since they opened. Totals change as connections close. IP addresses do not identify a specific site, model or session. Logged content bytes appear separately in Overview."
            )
            .frame(maxWidth: .infinity, alignment: .leading).padding(18)
        }
    }
    func total(_ values: [Int?]) -> String {
        values.isEmpty || values.contains(nil) ? "—" : shortBytes(values.compactMap { $0 }.reduce(0, +))
    }
    func summary(_ label: String, _ value: String, _ tint: Color) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).hintLabel()
            Text(value).font(.system(size: height <= 820 ? 18 : 20, weight: .semibold)).foregroundStyle(tint).monospacedDigit()
        }.padding(.horizontal, 20).frame(maxWidth: .infinity, alignment: .leading)
    }
}
