import SwiftUI

struct OverviewSessions: View {
    @ObservedObject var m: AppState
    @ObservedObject var store: OverviewStore
    let report: OverviewReport
    let tip: HoverTip
    let narrow: Bool
    var rowHeight: CGFloat = 46
    private static let limit = 60

    private typealias Session = OverviewReport.Session
    private var selection: OverviewSelection { m.view.overview }

    var body: some View {
        VStack(spacing: 0) {
            let sessions = report.usage.sessions
            header(sessions)
            sorting
            Hairline()
            let rows = selection.listed(sessions)
            if rows.isEmpty {
                Text(selection.state == nil ? "No sessions in the last 7 days" : "None in the last 7 days")
                    .hintLabel().frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(rows.prefix(Self.limit)) { row($0) }
                        if rows.count > Self.limit {
                            Button { openSessions() } label: {
                                Text("+\(number(rows.count - Self.limit)) more")
                                    .font(.system(size: 12, weight: .semibold)).foregroundStyle(aqua)
                                    .frame(maxWidth: .infinity).frame(height: 40).contentShape(Rectangle())
                            }.buttonStyle(.plain).help("Open Sessions")
                        }
                    }
                    // A new order starts at the top.
                }.id("\(selection.sort)/\(selection.ascending)/\(selection.state ?? "")")
            }
        }.background(secondaryInk.opacity(0.03))
    }

    private func openSessions() {
        let computer = m.query.computer
        m.navigate(.request)
        m.chooseComputer(computer)
    }

    private var link: some View { PageLink(title: "Sessions", page: .request) { openSessions() } }

    private func header(_ sessions: [Session]) -> some View {
        HStack(spacing: narrow ? 1 : 5) {
            link
            Text("7d").hintLabel()
            Spacer(minLength: 0)
            ForEach(OverviewSelection.states, id: \.self) { state in
                let count = sessions.count { $0.state == state }
                let on = selection.state == state
                Button { m.view.overview.state = on ? nil : state } label: {
                    HStack(spacing: 5) {
                        SessionMark(state: state)
                        Text(number(count)).font(.system(size: 12, weight: .semibold)).monospacedDigit()
                            .foregroundStyle(on ? primaryInk : secondaryInk)
                    }.fixedSize().padding(.horizontal, narrow ? 6 : 8).frame(height: 22)
                        .background {
                            if on { Capsule().fill(highlight).overlay(Capsule().stroke(line)) }
                        }.contentShape(Capsule())
                }.buttonStyle(.plain).help(on ? "Show all sessions" : "Show only: " + state)
                    .accessibilityLabel(state).accessibilityValue(number(count))
                    .accessibilityAddTraits(on ? .isSelected : [])
            }
        }.padding(.leading, narrow ? 12 : 15).padding(.trailing, narrow ? 8 : 14).padding(.top, 11)
            .frame(height: 38)
    }

    private var sorting: some View {
        HStack(spacing: 1) {
            ForEach(OverviewSelection.Sort.allCases, id: \.self) { sort in
                let on = selection.sort == sort
                let label = sort == .metric ? selection.metric.title : sort.rawValue
                let hint = sort == .metric ? label : sort.hint
                if sort == .metric { Spacer(minLength: 0) }
                Button { m.view.overview.sort(by: sort) } label: {
                    HStack(spacing: 3) {
                        Text(label)
                        if on { Image(systemName: selection.ascending ? "arrow.up" : "arrow.down").font(.system(size: 11)) }
                    }.font(.system(size: 12, weight: .medium)).foregroundStyle(on ? aqua : secondaryInk)
                        .fixedSize().padding(.horizontal, narrow ? 5 : 7).frame(height: 24).contentShape(Rectangle())
                }.buttonStyle(.plain).help(on ? "Reverse the order" : "Sort by " + hint)
                    .accessibilityLabel("Sort by " + hint)
                    .accessibilityValue(on ? selection.ascending ? "Reversed" : "On" : "")
                    .accessibilityAddTraits(on ? .isSelected : [])
            }
        }.padding(.horizontal, narrow ? 7 : 8).padding(.top, 4).padding(.bottom, 6)
    }

    private func row(_ session: Session) -> some View {
        let name = session.title.flatMap { $0.isEmpty ? nil : $0 }
        let title = name ?? session.project.known
        let value = selection.metric.text(session.amount(selection.metric))
        let last = age(report.now - session.last)
        let owner = m.query.computer.isEmpty && (report.computers?.count ?? 0) > 1 ? session.origins.map(\.name).joined(separator: " + ") : nil
        return Button { m.open(session) } label: {
            HStack(spacing: narrow ? 7 : 9) {
                SessionMark(state: session.state)
                SessionIcon(app: session.app, size: narrow ? 18 : 20)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.system(size: 12.5, weight: .semibold)).lineLimit(1)
                    HStack(spacing: 5) {
                        if name != nil { Text(session.project.known).lineLimit(1).layoutPriority(-1) }
                        if let owner, !owner.isEmpty {
                            Text(owner + " · " + last).lineLimit(1).truncationMode(.middle).help(owner)
                        } else { Text(last).fixedSize() }
                        if session.running > 0 {
                            Text("+\(session.running)").fontWeight(.semibold).foregroundStyle(aqua).fixedSize()
                        }
                    }.font(.system(size: 11.5)).foregroundStyle(secondaryInk).monospacedDigit()
                }
                Spacer(minLength: 0)
                Text(value).font(.system(size: 12.5, weight: .semibold)).monospacedDigit().fixedSize()
            }.padding(.horizontal, narrow ? 10 : 13).frame(height: rowHeight).contentShape(Rectangle())
        }.buttonStyle(.plain).modifier(HoverRow())
            .tip(tip) { content(session, title) }
            .accessibilityLabel("\(title), \(session.status)")
            .accessibilityValue("\(agentName(session.app)), last activity \(last), \(value)")
    }

    private func content(_ session: Session, _ title: String) -> HoverTip.Content {
        var rows = [
            ("Status", session.status), ("Last activity", clockTime(session.last, seconds: false)),
            ("Cost", dollars(session.usd)), ("Tokens", compact(session.tokens, digits: 3)),
            ("Messages", number(session.messages)), ("Bytes", shortBytes(session.bytes)),
            ("Agent time", minutes(session.minutes)),
        ]
        if !Calendar.current.isDate(Date(ms: session.last), inSameDayAs: Date(ms: report.now)) {
            rows[1].1 = shortDay(Date(ms: session.last)) + ", " + rows[1].1
        }
        if (report.computers?.count ?? 0) > 1 {
            rows.append(("Computer", session.origins.map(\.name).joined(separator: " + ")))
        }
        if let asOf = session.asOf { rows.append(("As of", stamp(asOf))) }
        if session.subagents > 0 {
            let running = session.running > 0 ? " (\(session.running) running)" : ""
            rows.append(("Subagents", number(session.subagents) + running))
        }
        return .init(title, rows)
    }

    private func age(_ ms: Int) -> String {
        let minutes = max(0, ms) / 60_000
        if minutes < 1 { return "now" }
        return minutes < 60 ? "\(minutes)m" : minutes < 1440 ? "\(minutes / 60)h" : "\(minutes / 1440)d"
    }
}

extension OverviewSelection.Sort {
    var hint: String {
        switch self {
        case .status: "status, sessions that need attention first"
        case .recent: "last activity"
        case .metric: "selected metric"
        case .time: "agent time, subagents included"
        }
    }
}

struct SessionMark: View {
    let state: String

    var body: some View {
        Group {
            switch state {
            case "Attention": symbol("hand.raised.fill", gold)
            case "Ready for input": symbol("text.bubble", aqua)
            case "Ended in error": symbol("exclamationmark.triangle", danger)
            case "Quiet": Circle().fill(secondaryInk).frame(width: 5, height: 5)
            default: LiveMark(shape: .ring, color: aqua)
            }
        }.frame(width: 16, height: 16).accessibilityHidden(true)
    }

    private func symbol(_ name: String, _ color: Color) -> some View {
        Image(systemName: name).font(.system(size: 12, weight: .semibold)).foregroundStyle(color)
    }
}
