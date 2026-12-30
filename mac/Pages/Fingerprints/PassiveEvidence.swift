import SwiftUI

enum EvidenceFilter: String, CaseIterable {
    case all = "All", different = "Different IDs", unconfirmed = "Unconfirmed"

    func includes(_ signal: Signal) -> Bool {
        let paired = !signal.requested.isEmpty && !signal.returned.isEmpty
        switch self {
        case .all: return true
        case .different: return paired && signal.requested != signal.returned
        case .unconfirmed: return !paired
        }
    }
}

struct PassiveEvidence: View {
    @Environment(\.dashboardHeight) private var height
    @Environment(\.dashboardWidth) private var width
    @ObservedObject var m: AppState
    let report: Report
    private var visible: [Signal] { report.evidence.filter(m.evidenceFilter.includes) }
    private var usage: [Breakdown] {
        if m.evidenceFilter == .all { return report.models }
        return visible.map { row in
            let identifier = [row.returned, row.observed, row.requested].first { !$0.isEmpty } ?? "Unknown"
            return Breakdown(name: identifier, stats: row.stats)
        }.sorted { ($0.stats.tokens ?? 0) > ($1.stats.tokens ?? 0) }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Caption(name: "Model evidence", icon: "touchid")
                Tag(title: "Passive observation")
                Spacer()
                if !report.evidence.isEmpty {
                    Segments(
                        items: EvidenceFilter.allCases.map(\.rawValue),
                        value: Binding(
                            get: { m.evidenceFilter.rawValue },
                            set: { m.evidenceFilter = EvidenceFilter(rawValue: $0) ?? .all }),
                        title: { name in
                            let filter = EvidenceFilter(rawValue: name) ?? .all
                            return name + "  " + number(report.evidence.filter(filter.includes).count)
                        })
                }
            }.bar()
            if visible.isEmpty {
                Blank(title: "No matching model evidence", reason: "Try a longer time range or choose a different filter.", icon: "touchid")
                if m.evidenceFilter != .all || !m.filterValues.isEmpty || !m.draftSearch.isEmpty {
                    Button("Clear filters") {
                        m.evidenceFilter = .all
                        m.draftSearch = ""
                        m.submitSearch()
                        m.clearFilters()
                    }.buttonStyle(GlassCommand())
                }
            } else {
                Note(text: "Aliases and version suffixes can change IDs. Logs cannot authenticate a provider.")
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 19).padding(.vertical, 12)
                Hairline()
                if split {
                    let evidenceWidth = (width - 0.7) * 1.12 / 2.12
                    HStack(alignment: .top, spacing: 0) {
                        evidence(width: evidenceWidth).frame(width: evidenceWidth)
                        Hairline(vertical: true)
                        usageTable(width: width - evidenceWidth - 0.7)
                    }
                } else {
                    evidence(width: width)
                    usageTable(width: width)
                }
            }
        }
    }

    private var split: Bool { width >= 1650 && height < 850 }

    private func evidence(width: CGFloat) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: split ? 8 : 12) {
                Text("Client / Provider").frame(width: max(130, width * 0.145), alignment: .leading)
                Text("Requested → Returned").frame(maxWidth: .infinity, alignment: .leading)
                Text("Version / Fingerprint").frame(width: max(165, width * 0.185), alignment: .leading)
                Text("Responses").frame(width: 80, alignment: .trailing)
                Text("Model ID").frame(width: max(130, width * 0.145), alignment: .leading)
                Color.clear.frame(width: 12)
            }.hintLabel().padding(.horizontal, 19).frame(height: 32).background(secondaryInk.opacity(0.04))
            Hairline()
            ForEach(visible) { s in
                let paired = !s.requested.isEmpty && !s.returned.isEmpty
                let same = s.requested == s.returned
                Button {
                    m.drill(signal: s.key)
                } label: {
                    HStack(spacing: split ? 8 : 12) {
                        VStack(alignment: .leading, spacing: 5) {
                            Text(agentName(s.app)).fontWeight(.semibold)
                            Text(s.provider.known).hintLabel()
                        }.frame(width: max(130, width * 0.145), alignment: .leading)
                        VStack(alignment: .leading, spacing: 5) {
                            Text(s.requested.isEmpty ? "Request ID unavailable" : s.requested)
                            Label(
                                s.returned.isEmpty
                                    ? (s.observed.isEmpty ? "Reply ID unavailable" : "Observed · " + s.observed)
                                    : s.returned, systemImage: "arrow.turn.down.right"
                            ).foregroundStyle(aqua)
                        }.frame(maxWidth: .infinity, alignment: .leading).help(
                            [s.requested, s.returned, s.observed].joined(separator: "\n"))
                        VStack(alignment: .leading, spacing: 5) {
                            Text(s.version.isEmpty ? "—" : s.version)
                            Text(s.fingerprint.isEmpty ? "Not reported" : s.fingerprint).hintLabel().help(s.fingerprint)
                        }.frame(width: max(165, width * 0.185), alignment: .leading)
                        Text(number(s.stats.responses)).frame(width: 80, alignment: .trailing)
                        Tag(
                            title: paired ? (same ? "Same ID" : "Different IDs") : "Unconfirmed",
                            color: paired ? (same ? aqua : gold) : secondaryInk
                        ).frame(width: max(130, width * 0.145), alignment: .leading)
                        Image(systemName: "chevron.right").frame(width: 12).foregroundStyle(secondaryInk)
                    }.lineLimit(1).monospacedDigit().padding(.horizontal, 19).frame(height: min(58, max(52, height * 0.058))).contentShape(
                        Rectangle())
                }.buttonStyle(.plain).modifier(HoverRow()).help("Show matching requests")
            }
        }
    }

    private func usageTable(width: CGFloat) -> some View {
        let rows = usage
        return VStack(spacing: 0) {
            HStack {
                Caption(name: "Usage by model", icon: "cpu", count: rows.count)
                Spacer()
            }.bar()
            ForEach(-1..<rows.count, id: \.self) { index in
                let row = index < 0 ? nil : rows[index]
                HStack(spacing: 8) {
                    Group {
                        if let row { ModelName(id: row.name) } else { Text("Model") }
                    }.frame(maxWidth: .infinity, alignment: .leading)
                    ForEach(
                        Array(["Input", "Output", "Cache read", "Cache write", "Total", "Tools"].enumerated()),
                        id: \.offset
                    ) { i, name in
                        let numbers = [
                            row?.stats.input, row?.stats.output, row?.stats.cached, row?.stats.written,
                            row?.stats.tokens, row?.stats.tools,
                        ]
                        Text(row == nil ? name : compact(numbers[i])).frame(width: split ? max(80, width * 0.10) : max(96, width * 0.11), alignment: .trailing)
                    }
                }.lineLimit(1).monospacedDigit().padding(.horizontal, 19).frame(height: row == nil ? 30 : min(42, max(32, height * 0.06 - 22)))
                    .foregroundStyle(row == nil ? secondaryInk : primaryInk)
                    .background(row == nil ? secondaryInk.opacity(0.04) : Color.clear)
                Hairline()
            }
            Note(text: "Cache fields can overlap input tokens. Totals follow each client’s usage records.").frame(
                maxWidth: .infinity, alignment: .leading
            ).padding(.horizontal, 19).padding(.vertical, 7)
        }
    }
}
