import SwiftUI

extension SessionRow {
    var modelLabel: String {
        let extra = stats.models - 1
        return ModelFamily.shortName(model).known + (extra > 0 ? " +\(extra)" : "")
    }

    var canFollow: Bool { isLocal && state == "Working" }

    var tint: Color { stateTint(state) }

    var displayedStatus: String {
        status == "Last active" ? status + " " + clockTime(stats.last ?? lastStatusTime, seconds: false) : status
    }
}

struct SessionStatus: View {
    let row: SessionRow

    var body: some View {
        HStack(spacing: 5) {
            Circle().frame(width: 6, height: 6)
            Text(row.displayedStatus).font(.system(size: 12, weight: .medium))
        }.foregroundStyle(row.tint).fixedSize()
    }
}

struct SessionHeader<Controls: View>: View {
    let session: SessionContext
    let report: Report?
    @ViewBuilder let controls: Controls
    @State private var narrow = true
    @Environment(\.sessionLayout) private var layout
    private var inset: CGFloat {
        if narrow && layout.height < 610 { return 7 }
        return narrow ? min(12, max(9, layout.height * 0.02 - 1)) : min(15, max(9, layout.height * 0.03 - 6))
    }
    @State private var feedback: String?

    private var row: SessionRow { session.row }
    private var info: SessionInfo? { report?.sessionInfo }
    private var subagent: Bool { session.family != nil && session.whole == nil }

    var body: some View {
        VStack(spacing: inset - 2) {
            HStack(spacing: 10) {
                SessionIcon(app: row.app, size: 28)
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 10) { identity; activity.hintLabel() }
                    HStack(spacing: 12) {
                        crumb
                        item("Project ID", info?.projectID).fixedSize()
                        item(subagent ? "Subagent ID" : "Session ID", row.thread, note: logSize)
                        if row.isLocal { item("Path", info?.projectPath) }
                        Spacer(minLength: 0)
                    }.hintLabel()
                }
            }
            Hairline()
            figures
        }.lineLimit(1).padding(.horizontal, 19).padding(.vertical, inset)
            .onGeometryChange(for: Bool.self) { $0.size.width < 860 } action: { narrow = $0 }
            .overlay(alignment: .bottomTrailing) {
                if let feedback {
                    Text(feedback).font(.system(size: 12)).padding(.horizontal, 10).padding(.vertical, 7)
                        .modifier(FloatingGlass()).padding(.trailing, 19).offset(y: 26).allowsHitTesting(false)
                }
            }
            .task(id: feedback) {
                if feedback != nil {
                    try? await Task.sleep(for: .milliseconds(1600))
                    if !Task.isCancelled { feedback = nil }
                }
            }
    }

    private var identity: some View {
        let name = subagent ? row.subagentTitle : row.displayTitle
        let others = report?.modelUsage?.map(\.name).filter { $0 != row.model } ?? []
        let owner = session.m.sessionOwner(row).map { $0 + " · " } ?? ""
        let listed = ([row.model] + others).map(\.known).joined(separator: ", ")
        let extra = others.isEmpty ? "" : " +\(others.count)"
        let source = subagent ? "Subagent · \(ModelFamily.shortName(row.model).known)\(extra)"
            : "\(owner)\(agentName(row.app)) · \(session.whole == nil ? row.modelLabel : ModelFamily.shortName(row.model).known + extra)"
        return HStack(spacing: narrow ? 10 : 14) {
            Text(name).font(.system(size: 16, weight: .semibold)).truncationMode(.middle).help(name)
            Text(source).font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(secondaryInk).truncationMode(.middle)
                .help("Latest model first · " + listed)
        }
    }

    private var activity: some View {
        let last = session.whole?.last ?? row.stats.last
        return HStack(spacing: narrow ? 13 : 16) {
            HStack(spacing: 3) {
                SessionStatus(row: row)
                if row.canFollow { controls }
            }
            Spacer(minLength: 0)
            Text("Last call " + moment(last)).monospacedDigit().fixedSize().help("Started " + stamp(row.stats.first) + " · Last call " + stamp(last))
        }.frame(height: 22)
    }

    private func moment(_ ms: Int?) -> String {
        let day = ms.map { Calendar.current.isDateInToday(Date(ms: $0)) ? "" : exactDay($0) + " " } ?? ""
        return day + clockTime(ms)
    }

    // Leads from a subagent to the session that started it.
    @ViewBuilder private var crumb: some View {
        if !row.parent.isEmpty {
            if let root = session.family?.root ?? session.parent {
                Button { session.m.view.sessionID = root.id } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "arrow.turn.left.up").font(.system(size: 11))
                        Text(root.displayTitle).fontWeight(.medium)
                    }.foregroundStyle(aqua).frame(height: 22).contentShape(Rectangle())
                }.buttonStyle(.plain).help("Open the session that started it · " + root.displayTitle)
            } else {
                Text("Subagent").help("Started by session \(row.parent), which is not on this page")
            }
        }
    }

    private var logSize: String {
        guard let info else { return "" }
        let asOf = info.asOf.map { " as of " + clockTime($0, seconds: false) } ?? ""
        return " · Log file" + asOf + " · " + shortBytes(info.fileBytes)
    }

    private func item(_ label: String, _ value: String?, note: String = "") -> some View {
        Button { copy(label, value) } label: {
            HStack(spacing: 5) {
                Text(label).fixedSize()
                Text(value ?? "—").font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(primaryInk).truncationMode(.middle)
                Image(systemName: "doc.on.doc").font(.system(size: 11))
            }.font(.system(size: 12)).frame(height: 22).contentShape(Rectangle())
        }.buttonStyle(.plain).modifier(HoverRow()).disabled(value == nil)
            .accessibilityLabel("Copy " + label)
            .help(value.map { "Copy " + label + " · " + $0 + note } ?? "Not recorded")
    }

    private func copy(_ label: String, _ value: String?) {
        guard let value else { return }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        feedback = pasteboard.setString(value, forType: .string) ? label + " copied" : "Could not copy " + label
    }

    private var figures: some View {
        let stats = row.stats
        let family = session.whole
        let tokens = family?.tokens ?? row.tokens
        let cost = family?.cost ?? stats.cost ?? report?.total.cost
        let responses = family?.responses ?? stats.responses
        let tools = family?.tools ?? stats.tools
        var tokenHelp = number(tokens) + " tokens"
        if let family { tokenHelp = family.split }
        else if let within = session.family { tokenHelp += " · " + share(within.fraction(row)) + " of the session" }
        let hit = family == nil ? stats.cachedShare : (family?.stats ?? report?.total)?.cachedShare
        return HStack(spacing: 0) {
            figure("Tokens", compact(tokens), tokenHelp, first: true)
            figure("Token hit rate", share(hit), "Cached input tokens divided by all input tokens", color: aqua)
            figure("Cost", report == nil && cost == nil ? "—" : dollars(cost), costNote)
            figure("Model calls", number(responses),
                   countLabel(responses, "model call") + " · " + countLabel(tools, "tool call"))
            if let family {
                figure("Agent time", minutes(stats.minutes + family.subagentMinutes),
                       "Main agent \(minutes(stats.minutes)) · subagents \(minutes(family.subagentMinutes)), partly at the same time")
            } else {
                figure("Active time", minutes(stats.minutes),
                       "Minutes with activity · \(stamp(stats.first)) – \(stamp(stats.last))")
            }
        }.monospacedDigit()
    }

    private func figure(_ label: String, _ value: String, _ help: String,
                        first: Bool = false, color: Color = primaryInk) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label).hintLabel()
            Text(value).font(.system(size: 16, weight: .semibold)).foregroundStyle(color)
        }.padding(.leading, first ? 0 : 16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(alignment: .leading) { if !first { Hairline(vertical: true) } }
            .help(help)
    }
}
