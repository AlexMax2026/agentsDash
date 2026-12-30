import SwiftUI

// The header, charts and calls are in different scroll contexts but share one set of dimensions.
struct SessionLayout {
    let width: CGFloat
    let height: CGFloat
    var list: CGFloat { min(374, max(300, width / 4)) }
    var detail: CGFloat { max(0, width - list - 0.7) }
    var narrow: Bool { detail < 860 }
    var usage: CGFloat { min(184, max(164, height * 0.38 - 34)) }
    var listRow: CGFloat { min(58, max(52, height * 0.04 + 31)) }
    var inset: CGFloat { min(9, max(8, height * 0.03 - 7)) }
    var modelBar: CGFloat { min(42, max(34, height * 0.04 + 14)) }
    var callBar: CGFloat { min(44, max(38, height * 0.03 + 23)) }
    var callHead: CGFloat { min(32, max(28, height * 0.02 + 18)) }
    var callRow: CGFloat { min(60, max(48, height * 0.02 + 38)) }
    var gap: CGFloat { min(16, max(8, detail * 0.013)) }
    var lead: CGFloat { min(228, max(136, detail * 0.2)) }
    var tokens: CGFloat { min(96, max(80, detail * 0.1)) }

    func showsModels(count: Int, available: CGFloat, raw: Bool) -> Bool {
        let summary = modelBar + ModelColumns.sessionHeight(rows: count) + usage
        let calls = callBar + callHead + 3 * (raw ? 38 : callRow)
        return summary + calls + 4 * 0.7 <= available
    }
}

extension EnvironmentValues {
    @Entry var sessionLayout = SessionLayout(width: 984, height: 805)
}

struct SessionExplorer: View {
    @ObservedObject var m: AppState
    // Sessions showing their subagents. The rest fold them into one line.
    @State private var expanded = Set<String>()
    // Sessions showing all their subagents, not only the largest.
    @State private var unabridged = Set<String>()

    var body: some View {
        GeometryReader { geo in
            let layout = SessionLayout(width: geo.size.width, height: geo.size.height)
            content(layout).environment(\.sessionLayout, layout)
        }
    }

    private func content(_ layout: SessionLayout) -> some View {
        let report = m.requestReport
        let threads = report?.threads ?? []
        let groups = SessionGroup.list(threads, report?.groups ?? [])
        let selected = threads.first { $0.id == m.view.sessionID } ?? groups.first?.root
        return HStack(spacing: 0) {
            VStack(spacing: 0) {
                // The header stays while another state or order loads.
                header(groups)
                SessionStateFilter(m: m).accessibilityLabel("Status")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 19).padding(.bottom, 8)
                Hairline()
                if let report {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(groups) { group in
                                VStack(spacing: 0) { rows(group, selected: selected?.id) }
                            }
                            Pager(m: m, count: report.threadCount)
                        }
                    }.id(m.query.offset)
                } else {
                    Spacer(minLength: 0)
                }
            }.frame(width: layout.list)
            Hairline(vertical: true)
            if report == nil {
                if let issue = m.readIssue {
                    UnreadIndex(reason: issue)
                } else {
                    ProgressView(m.query.search.isEmpty ? "Reading the local index…" : "Searching…")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            } else if let row = selected {
                let scope = Trace(
                    app: row.app, thread: row.thread, start: m.lastQuery?.edges.first ?? 0,
                    end: m.lastQuery?.edges.last ?? 0, window: m.lastQuery?.window ?? "",
                    direction: m.lastQuery?.direction ?? "", content: m.lastQuery?.content ?? "",
                    computer: m.lastQuery?.computer ?? "")
                // Discard the previous trace and any local preview when the computer filter changes.
                let family = groups.first { !$0.subagents.isEmpty && $0.contains(row) }
                Detail(
                    origin: scope, live: m.active && !m.paused && m.span == nil && m.back != .history,
                    session: SessionContext(m: m, row: row, parent: parent(of: row, in: threads), family: family)
                ).id([row.id, scope.computer])
            } else {
                Blank(title: "No sessions", reason: "Select a different range or clear filters.")
            }
        }
        .onChange(of: selected?.id, initial: true) { _, id in
            m.openSession = id
        }
        .onDisappear { m.openSession = nil }
    }

    private func parent(of row: SessionRow, in threads: [SessionRow]) -> SessionRow? {
        threads.first { $0.app == row.app && $0.thread == row.parent }
    }

    private func header(_ groups: [SessionGroup]) -> some View {
        HStack(spacing: 6) {
            Text(m.requestReport.map { countLabel($0.threadCount, "session") } ?? "Sessions")
                .font(.system(size: 13, weight: .semibold)).monospacedDigit()
            if let count = m.requestReport?.subagentCount, count > 0 {
                Text("· " + countLabel(count, "subagent")).font(.system(size: 13, weight: .medium))
                    .foregroundStyle(secondaryInk).monospacedDigit().lineLimit(1)
            }
            Spacer(minLength: 0)
            listMenu(groups)
        }.padding(.leading, 19).padding(.trailing, 9).frame(height: 35)
    }

    private func listMenu(_ groups: [SessionGroup]) -> some View {
        let order = m.view.sessionOrder ?? SessionOrder()
        let folding = groups.filter { !$0.subagents.isEmpty }.map(\.id)
        let open = expanded.isSuperset(of: folding)
        return Menu {
            Section("Sort by") {
                ForEach(SessionOrder.Column.allCases, id: \.self) { column in
                    Button {
                        m.sortSessions(by: column)
                    } label: {
                        if column == order.column {
                            Label(column.title, systemImage: order.ascending ? "arrow.up" : "arrow.down")
                        } else {
                            Text(column.title)
                        }
                    }
                }
            }
            if !folding.isEmpty {
                Divider()
                Button(open ? "Hide subagents" : "Show subagents") {
                    if open { expanded.subtract(folding) } else { expanded.formUnion(folding) }
                }
            }
        } label: {
            HStack(spacing: 5) {
                Text(order.column.title).lineLimit(1)
                Image(systemName: order.ascending ? "arrow.up" : "arrow.down")
            }.font(.system(size: 12, weight: .medium)).toolLabel()
        }.toolMenu().accessibilityLabel("Sort sessions").accessibilityValue(order.column.title)
            .help("Sorted by \(order.column.title). Select the same column again to reverse the order.")
    }

    @ViewBuilder private func rows(_ group: SessionGroup, selected: String?) -> some View {
        let open = expanded.contains(group.id)
        // The selected subagent stays in view when the rest fold.
        let folded = SubagentSummary(group, without: selected)
        let largest = open && !unabridged.contains(group.id) ? Array(group.subagents.prefix(Self.largest)) : group.subagents
        let shown = open
            ? group.subagents.filter { row in largest.contains { $0.id == row.id } || row.id == selected }
            : group.subagents.filter { $0.id == selected }
        let hidden = open ? group.subagents.count - shown.count : 0
        SessionListRow(
            row: group.root, family: group, owner: m.sessionOwner(group.root), selected: group.root.id == selected
        ) { m.view.sessionID = group.root.id }
        if folded.count > 0 {
            Button {
                if open { expanded.remove(group.id) } else { expanded.insert(group.id) }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "chevron.right").font(.system(size: 11, weight: .medium))
                        .rotationEffect(.degrees(open ? 90 : 0))
                    Circle().fill(subagentTint).frame(width: 8, height: 8)
                    Text(open || shown.isEmpty ? countLabel(group.subagents.count, "subagent")
                        : countLabel(folded.count, "more subagent"))
                    Spacer(minLength: 0)
                    if !open, let note = folded.note {
                        HStack(spacing: 5) {
                            Circle().frame(width: 6, height: 6)
                            Text(note).font(.system(size: 11.5, weight: .semibold))
                        }.foregroundStyle(folded.attention > 0 ? gold : aqua).fixedSize()
                    }
                    Text(compact(group.subagentTokens)).fontWeight(.medium).foregroundStyle(primaryInk).fixedSize()
                    Text(portion(Double(group.subagentTokens) / Double(max(1, group.tokens)))).fixedSize()
                }.hintLabel().monospacedDigit().lineLimit(1).padding(.leading, 53).padding(.trailing, 13).frame(height: 30)
                    .overlay(alignment: .topLeading) { Branch(height: 30, last: shown.isEmpty) }
                    .contentShape(Rectangle())
            }.buttonStyle(.plain).modifier(HoverRow()).help(group.split + "\n" + folded.help)
                .accessibilityValue(open ? "Expanded" : "Folded")
        }
        ForEach(shown) { row in
            SubagentRow(
                row: row, family: group, owner: m.sessionOwner(row), selected: row.id == selected,
                last: row.id == shown.last?.id && hidden == 0
            ) { m.view.sessionID = row.id }
        }
        if hidden > 0 {
            let rest = group.subagents.filter { row in !shown.contains { $0.id == row.id } }
            Button { unabridged.insert(group.id) } label: {
                HStack(spacing: 6) {
                    Text(countLabel(hidden, "more subagent") + " · " + compact(rest.reduce(0) { $0 + $1.tokens }))
                    Spacer(minLength: 0)
                    Text("Show all").foregroundStyle(aqua)
                }.hintLabel().monospacedDigit().lineLimit(1).padding(.leading, 53).padding(.trailing, 13).frame(height: 30)
                    .overlay(alignment: .topLeading) { Branch(height: 30, last: true) }
                    .contentShape(Rectangle())
            }.buttonStyle(.plain).modifier(HoverRow())
        }
    }

    // Subagents an open session lists before "Show all".
    private static let largest = 10
}

private struct SelectedRow: ViewModifier {
    let selected: Bool
    var tint = aqua
    func body(content: Content) -> some View {
        content.background(selected ? tint.opacity(0.10) : .clear)
            .overlay(alignment: .leading) { if selected { Rectangle().fill(tint).frame(width: 3) } }
            .contentShape(Rectangle())
    }
}

struct SessionListRow: View {
    @Environment(\.sessionLayout) private var layout
    let row: SessionRow
    // The session with its subagents, when it has any.
    var family: SessionGroup?
    // The computer of the session, while more than one is known.
    let owner: String?
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                SessionIcon(app: row.app)
                VStack(spacing: 4) {
                    HStack(spacing: 8) {
                        if !row.parent.isEmpty {
                            Image(systemName: "arrow.turn.down.right").font(.system(size: 11))
                                .foregroundStyle(secondaryInk).accessibilityLabel("Subagent")
                        }
                        SessionTitle(row: row, size: 13.5, weight: .semibold)
                        Spacer(minLength: 0)
                        if row.state == "Quiet" {
                            SessionStatus(row: row)
                        } else {
                            Tag(title: row.displayedStatus, color: row.tint)
                        }
                    }
                    SessionUsage(row: row, owner: owner, family: family)
                }
            }.padding(.leading, 19).padding(.trailing, 13).frame(height: layout.listRow).modifier(SelectedRow(selected: selected))
        }.buttonStyle(.plain).modifier(HoverRow()).accessibilityAddTraits(selected ? .isSelected : [])
            .help("\(agentName(row.app)) · \(row.model.known)\nSession ID: \(row.thread)")
    }
}

private struct SubagentRow: View {
    let row: SessionRow
    let family: SessionGroup
    let owner: String?
    let selected, last: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 3) {
                HStack(spacing: 8) {
                    Text(row.subagentTitle).font(.system(size: 12.5, weight: .medium)).lineLimit(1)
                    Spacer(minLength: 0)
                    if row.state != "Quiet" { SessionStatus(row: row) }
                }
                SessionUsage(row: row, owner: owner, within: family)
            }.padding(.leading, 53).padding(.trailing, 13).frame(height: 46)
                .overlay(alignment: .topLeading) { Branch(height: 46, last: last) }
                .modifier(SelectedRow(selected: selected, tint: subagentTint))
        }.buttonStyle(.plain).modifier(HoverRow()).accessibilityAddTraits(selected ? .isSelected : [])
            .help("\(row.subagentTitle)\nSubagent · \(row.model.known)\nSession ID: \(row.thread)")
    }
}

// Connects a row to the parent session above it.
private struct Branch: View {
    let height: CGFloat
    let last: Bool

    var body: some View {
        Path { p in
            p.move(to: CGPoint(x: 26.5, y: 0))
            p.addLine(to: CGPoint(x: 26.5, y: last ? height / 2 : height))
            p.move(to: CGPoint(x: 26.5, y: height / 2))
            p.addLine(to: CGPoint(x: 40, y: height / 2))
        }.stroke(line, lineWidth: 1).accessibilityHidden(true)
    }
}

// Sessions in one project share a name. The end of the ID tells them apart.
private struct SessionTitle: View {
    let row: SessionRow
    let size: CGFloat
    let weight: Font.Weight

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 5) {
            Text(row.displayTitle).font(.system(size: size, weight: weight))
            Text(row.shortID).font(.system(size: 11.5, design: .monospaced)).foregroundStyle(secondaryInk).fixedSize()
        }.lineLimit(1)
    }
}

private struct SessionUsage: View {
    let row: SessionRow
    let owner: String?
    // The session that this row heads, with its subagents.
    var family: SessionGroup?
    // The session of a subagent row.
    var within: SessionGroup?

    var body: some View {
        let tokens = family?.tokens ?? row.tokens
        HStack(spacing: 5) {
            Text((owner.map { $0 + " · " } ?? "") + (within == nil ? row.modelLabel : ModelFamily.shortName(row.model).known))
                .truncationMode(.middle).foregroundStyle(secondaryInk)
            Spacer(minLength: 3)
            HStack(spacing: 7) {
                Text(recent).foregroundStyle(secondaryInk)
                if let family {
                    SplitMark(parts: [(mainAgentTint, Double(row.tokens)), (subagentTint, Double(family.subagentTokens))])
                } else if let within {
                    SplitMark(parts: [(subagentTint, max(0.03, within.fraction(row)))], whole: 1)
                }
                Text(compact(tokens)).fontWeight(.medium)
            }.fixedSize().help(help)
        }.font(.system(size: 12)).monospacedDigit().lineLimit(1)
    }

    private var help: String {
        if let family { return "Last call \(stamp(family.last))\n" + family.split }
        let tokens = "Last call \(stamp(row.stats.last)) · \(number(row.stats.tokens)) tokens"
        guard let within else { return tokens }
        return tokens + " · " + share(within.fraction(row)) + " of the session"
    }

    private var recent: String {
        guard let last = family?.last ?? row.stats.last else { return "—" }
        let date = Date(ms: last)
        return Calendar.current.isDateInToday(date) ? clockTime(last, seconds: false) : shortDay(date)
    }
}
