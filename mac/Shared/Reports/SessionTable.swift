import SwiftUI

struct SessionOrder: Codable, Equatable, Sendable {
    enum Column: String, Codable, CaseIterable, Sendable {
        case session, status, lastCall, tokens, bytes

        var title: String {
            switch self {
            case .session: "Session"
            case .status: "Status"
            case .lastCall: "Last call"
            case .tokens: "Tokens"
            case .bytes: "Sent / Received"
            }
        }
        var sortLabel: String {
            switch self {
            case .tokens: "total input and output tokens"
            case .bytes: "total sent and received bytes"
            default: title.lowercased()
            }
        }
        var width: CGFloat? {
            switch self {
            case .session: nil
            case .status: 144
            case .lastCall: 132
            case .tokens: 118
            case .bytes: 142
            }
        }
    }

    var column: Column = .lastCall
    var ascending = false

    func selecting(_ next: Column) -> Self {
        Self(column: next, ascending: next == column ? !ascending : next == .session || next == .status)
    }
}

struct SessionStateFilter: View {
    nonisolated static let values = ["", "Attention", "Ready for input", "Working", "Ended in error"]

    @ObservedObject var m: AppState

    var body: some View {
        ViewThatFits(in: .horizontal) {
            segments(Self.values)
            VStack(alignment: .leading, spacing: 4) {
                segments(Array(Self.values.prefix(3)))
                segments(Array(Self.values.dropFirst(3)))
            }
        }
    }

    private func segments(_ values: [String]) -> some View {
        Segments(
            items: values,
            value: Binding(get: { m.query.state }, set: { state in m.edit { $0.state = state } }),
            title: { $0.isEmpty ? "All" : $0 })
    }
}

struct SessionTable: View {
    @Environment(\.dashboardHeight) private var height
    @ObservedObject var m: AppState
    let report: Report
    var displayedOffset: Int?

    private func header(_ column: SessionOrder.Column) -> some View {
        let order = m.view.sessionOrder ?? SessionOrder()
        let selected = order.column == column
        let next = order.selecting(column)
        let leading = column == .session || column == .status
        return Button {
            m.sortSessions(by: column)
        } label: {
            HStack(spacing: 4) {
                Text(column.title)
                Image(systemName: selected ? (order.ascending ? "chevron.up" : "chevron.down") : "chevron.up.chevron.down")
                    .font(.system(size: 11, weight: .medium)).frame(width: 11)
            }.font(.system(size: 12, weight: .medium)).lineLimit(1)
                .frame(width: column.width, height: 34, alignment: leading ? .leading : .trailing)
                .frame(maxWidth: column.width ?? .infinity, alignment: .leading)
                .foregroundStyle(selected ? aqua : secondaryInk)
                .contentShape(Rectangle())
        }.buttonStyle(.plain)
            .accessibilityLabel(column.title)
            .accessibilityValue(selected ? (order.ascending ? "Sorted ascending" : "Sorted descending") : "Not sorted")
            .help("Sort by " + column.sortLabel + (next.ascending ? " in ascending order" : " in descending order"))
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Caption(name: "Sessions", icon: Page.request.icon, count: report.threadCount)
                Spacer()
                Text("Select a session to open its call chain").hintLabel()
            }.bar()
            Hairline()
            HStack(spacing: 12) {
                ForEach(SessionOrder.Column.allCases, id: \.self) { header($0) }
                Color.clear.frame(width: 12)
            }.padding(.horizontal, 19)
            Hairline()
            LazyVStack(spacing: 0) {
                ForEach(report.threads) { s in
                    Button {
                        m.open(s)
                    } label: {
                        sessionRow(s)
                    }.buttonStyle(.plain).modifier(HoverRow())
                }
                if report.threads.isEmpty {
                    Blank(
                        title: "No matching sessions", reason: "Try a different time range, status or filter.",
                        icon: "magnifyingglass")
                }
                Pager(m: m, count: report.threadCount, displayedOffset: displayedOffset)
            }
            HStack {
                Text("Logged content only  ·  ↑ toward model  ↓ from model  ·  Status inferred from recent events")
                    .hintLabel()
                Spacer()
                Button("Browse sessions  ›") { m.drill() }.buttonStyle(.plain).foregroundStyle(aqua)
            }.padding(.horizontal, 19).frame(height: 42)
        }
    }

    private func sessionRow(_ s: SessionRow) -> some View {
        let stats = s.stats
        return HStack(spacing: 12) {
            SessionName(row: s, owner: m.sessionOwner(s))
            VStack(alignment: .leading, spacing: 3) {
                Tag(title: s.displayedStatus, color: s.tint)
                Text(countLabel(stats.responses, "response")).hintLabel()
            }.frame(width: SessionOrder.Column.status.width, alignment: .leading)
                .help(["Latest event", s.lastKind, stamp(s.lastStatusTime)].filter { !$0.isEmpty }.joined(separator: " · "))
            VStack(alignment: .trailing, spacing: 3) {
                Text(clockTime(stats.last))
                Text("From \(clockTime(stats.first, seconds: false)) · \(minutes(stats.minutes))").hintLabel()
            }.frame(width: SessionOrder.Column.lastCall.width, alignment: .trailing).help(stamp(stats.last))
            VStack(alignment: .trailing, spacing: 3) {
                if stats.input == nil && stats.output == nil {
                    metric("Total", compact(stats.tokens))
                } else {
                    metric("In", compact(stats.input))
                    metric("Out", compact(stats.output))
                }
            }.frame(width: SessionOrder.Column.tokens.width, alignment: .trailing)
                .help("Input \(number(stats.input)) · Output \(number(stats.output)) · Total \(number(stats.tokens)) tokens")
            VStack(alignment: .trailing, spacing: 3) {
                metric("↑", shortBytes(stats.bytes == nil ? nil : stats.sent))
                metric("↓", shortBytes(stats.bytes == nil ? nil : stats.received))
            }.frame(width: SessionOrder.Column.bytes.width, alignment: .trailing)
                .help("Total logged content · \(number(stats.bytes)) bytes")
            Image(systemName: "chevron.right").foregroundStyle(secondaryInk).font(.system(size: 11)).frame(width: 12)
        }.monospacedDigit().lineLimit(1).padding(.horizontal, 19).frame(height: min(58, max(48, 0.06 * height))).contentShape(Rectangle())
    }

    private func metric(_ label: String, _ value: String) -> some View {
        HStack(spacing: 6) {
            Text(label).hintLabel()
            Text(value).font(.system(size: 12.5, weight: .medium))
        }
    }
}

struct SessionName: View {
    let row: SessionRow
    // The computer of the session, while more than one is known.
    let owner: String?

    var body: some View {
        HStack(spacing: 10) {
            SessionIcon(app: row.app)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 5) {
                    if !row.parent.isEmpty {
                        Image(systemName: "arrow.turn.down.right").font(.system(size: 11))
                            .foregroundStyle(secondaryInk).accessibilityLabel("Subagent")
                    }
                    Text(row.displayTitle).font(.system(size: 13.5, weight: .semibold))
                }
                let model = ModelFamily.shortName(row.model).known
                Text([owner, row.project.isEmpty ? nil : agentName(row.app), model].compactMap(\.self).joined(separator: "  ·  "))
                    .hintLabel().truncationMode(.middle)
            }.frame(maxWidth: .infinity, alignment: .leading)
        }.lineLimit(1).contentShape(Rectangle()).help("\(agentName(row.app)) · \(row.model.known)\nSession ID: \(row.thread)")
    }
}
