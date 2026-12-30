import SwiftUI

struct SourceSettings: View {
    @ObservedObject var m: AppState

    var body: some View {
        // Every client of one comparison has the same time. An older one means that it told no totals.
        let latest = m.sources.compactMap(\.compared?.time).max()
        VStack(alignment: .leading, spacing: 9) {
            HStack {
                Text("Log sources").font(.system(size: 14, weight: .semibold))
                Spacer()
                Text(latest.map { "Compared " + stamp($0) } ?? "No comparison yet")
                    .hintLabel().lineLimit(1).help(SourceText.schedule(latest))
            }.frame(height: 24)
            SettingsGroup {
                ForEach(m.sources) { source in
                    if source.id != m.sources.first?.id { Hairline() }
                    let comparison = m.sources.filter { $0.origin?.id == source.origin?.id }.compactMap(\.compared?.time).max()
                    SourceRow(source: source, latest: comparison, name: source.name(among: m.sources)) { since in
                        m.showUnitemized(since: since)
                        if let owner = source.origin { m.chooseComputer(owner.here ? Computer.this : owner.id) }
                    }
                }
                if m.sources.isEmpty {
                    Text("No log sources found.").hintLabel().frame(minHeight: 56)
                }
            }
            if let gap = SourceText.gap(m.sources) {
                Text("\(Text(gap.action).fontWeight(.semibold).foregroundStyle(gold)) \(gap.otherwise)")
                    .hintLabel().fixedSize(horizontal: false, vertical: true)
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct SourceRow: View {
    let source: Source
    let latest: Int?
    let name: String
    let showUnitemized: (_ since: Int) -> Void
    @Environment(\.settingsRequest) private var request
    @Environment(\.settingsHeight) private var height
    @State private var expanded = false

    private var summary: String {
        let files = countLabel(source.files, "file")
        if let compared = source.compared, compared.missing > 0 {
            return "\(files) · \(number(compared.missing)) of \(countLabel(compared.sessions, "session")) missing"
        }
        if source.failures > 0 || source.skipped > 0 {
            return "\(files) · \(source.failures) failed · \(source.skipped) skipped"
        }
        if source.vaultGaps > 0 { return files + " · " + countLabel(source.vaultGaps, "capture gap") }
        return files + (source.compared.map { " · " + SourceText.sessions($0, latest: latest) } ?? "")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button { expanded.toggle() } label: {
                HStack(spacing: 10) {
                    SessionIcon(app: source.app, size: 28)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(name).fontWeight(.semibold)
                        Text(summary).hintLabel().lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    tag
                    Image(systemName: expanded ? "chevron.down" : "chevron.right").foregroundStyle(secondaryInk)
                }
                .frame(minHeight: min(72, max(56, 40 + 0.03 * height))).contentShape(Rectangle())
            }.buttonStyle(.plain).help(summary)
            if expanded {
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("Last scanned " + stamp(source.scanned))
                        Spacer()
                        Text("\(source.failures) failed · \(source.skipped) skipped")
                    }.hintLabel()
                    if let time = source.asOf {
                        Text("Complete through " + stamp(time)).hintLabel()
                    }
                    if let text = source.compared?.text {
                        Text(text).font(.system(size: 12)).foregroundStyle(gold).fixedSize(horizontal: false, vertical: true)
                    }
                    if let compared = source.compared {
                        if compared.tokens > 0 { SourceMeter(compared: compared) }
                        result(compared).help(SourceText.explain(source.app, compared, latest: latest))
                        if let since = compared.since, compared.unitemized > 0 { link(compared.unitemized, since) }
                    } else {
                        Text("No comparison available yet.").hintLabel()
                    }
                }.padding(.leading, 38).padding(.bottom, 16)
            }
        }.settingAnchor(name)
            .onChange(of: request, initial: true) { if request?.target == name { expanded = true } }
    }

    private var tag: some View {
        let missing = (source.compared?.missing ?? 0) > 0
        let title = missing ? "Usage missing" : source.vaultGaps > 0 ? "Capture gaps" : source.status
        return Tag(title: title, color: title == "Readable" ? aqua : gold)
    }

    private func result(_ compared: Compared) -> some View {
        let missing = compared.missing > 0
        let sessions = Label {
            Text(SourceText.sessions(compared, latest: latest)).fontWeight(missing ? .semibold : .regular)
        } icon: {
            if compared.sessions > 0 {
                Image(systemName: missing ? "exclamationmark.triangle" : "checkmark").fontWeight(.semibold)
                    .foregroundStyle(missing ? gold : aqua)
            }
        }.labelStyle(CloseLabel())
        let tokens = SourceText.tokens(compared)
        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                sessions.fixedSize()
                Spacer(minLength: 0)
                tokens.fixedSize()
            }
            VStack(alignment: .leading, spacing: 3) {
                sessions
                tokens
            }.frame(maxWidth: .infinity, alignment: .leading)
        }.font(.system(size: 12)).foregroundStyle(missing ? gold : secondaryInk).monospacedDigit()
    }

    private func link(_ tokens: Int, _ since: Int) -> some View {
        Button { showUnitemized(since) } label: {
            HStack(spacing: 6) {
                Circle().fill(secondaryInk).frame(width: 8, height: 8)
                Text(compact(tokens, digits: 3) + " tokens not itemized  ›").fontWeight(.semibold).foregroundStyle(aqua)
            }.font(.system(size: 12)).monospacedDigit().contentShape(Rectangle())
        }.buttonStyle(.plain).help("Show this usage on the Model page")
    }
}

private struct CloseLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 6) {
            configuration.icon
            configuration.title
        }
    }
}

private struct SourceMeter: View {
    let compared: Compared

    var body: some View {
        let found = compared.tokens - compared.missingTokens - compared.unitemized
        PartsBar(
            parts: [(aqua, Double(found)), (gold, Double(compared.missingTokens)), (secondaryInk, Double(compared.unitemized))],
            floor: 3
        ).frame(height: 7).clipShape(Capsule())
    }
}

enum SourceText {
    static func sessions(_ compared: Compared, latest: Int?) -> String {
        let all = compared.sessions, missing = compared.missing
        if all == 0 { return "No session has a log to compare" }
        if missing > 0 { return "\(number(missing)) of \(countLabel(all, "session")) \(missing == 1 ? "is" : "are") missing" }
        if compared.time == latest { return countLabel(all, "session") + (all == 1 ? " matches" : " match") }
        return countLabel(all, "session") + " matched on " + exactDay(compared.time)
    }

    static func tokens(_ compared: Compared) -> Text {
        let all = compact(compared.tokens, digits: 3) + " tokens" + (compared.since.map { " since " + briefDay($0) } ?? "")
        guard compared.missing > 0 else { return Text(compared.sessions == 0 ? "" : all) }
        return Text("\(Text(compact(compared.missingTokens, digits: 3)).fontWeight(.semibold)) of \(all)")
    }

    static func explain(_ app: String, _ compared: Compared, latest: Int?) -> String {
        let name = agentName(app)
        var text = compared.tokens > 0 ? [found(name, compared)] : []
        if compared.gone > 0 {
            text.append(compared.gone == 1 ? "1 older session has no log any more, so it cannot be compared."
                : "\(number(compared.gone)) older sessions have no log any more, so they cannot be compared.")
        }
        if compared.time != latest { text.append("\(name) told no totals after \(exactDay(compared.time)).") }
        return text.joined(separator: " ")
    }

    private static func found(_ name: String, _ compared: Compared) -> String {
        let since = compared.since.map { " since " + briefDay($0) } ?? ""
        func percent(_ tokens: Int) -> String {
            share(min(0.999, max(0.001, Double(tokens) / Double(compared.tokens))))
        }
        if compared.missing > 0 {
            return "agentsDash has \(percent(compared.tokens - compared.missingTokens)) of the tokens that \(name) counted itself\(since)."
        }
        if compared.unitemized == 0 { return "agentsDash has every token that \(name) counted itself\(since)." }
        if compared.since != nil {
            return "\(name) counted \(compact(compared.tokens, digits: 3)) tokens in its runs\(since). \(percent(compared.unitemized)) of them have no record of their own."
        }
        return "agentsDash has \(percent(compared.tokens - compared.unitemized)) of the tokens that \(name) counted itself. \(name) logged no response for the rest."
    }

    static func gap(_ sources: [Source]) -> (action: String, otherwise: String)? {
        let names = sources.filter { ($0.compared?.missing ?? 0) > 0 }.map { $0.name(among: sources) }
        guard !names.isEmpty else { return nil }
        let write = names.count == 1 ? " writes its logs" : " write their logs"
        return (
            "Calibrate history to look for them again.",
            "If they stay missing, \(ListFormatter.localizedString(byJoining: names))\(write) in a new way and agentsDash needs an update.")
    }

    static func schedule(_ time: Int?) -> String {
        // Either nothing was compared yet, or no client tells its totals.
        guard let time else { return "No comparison with the clients' own totals yet." }
        let day = Date(ms: time), calendar = Calendar.current
        let name = calendar.isDateInToday(day) ? "today" : calendar.isDateInYesterday(day) ? "yesterday" : "on " + exactDay(time)
        return "Compared \(name) at \(clockTime(time, seconds: false)) with the totals that each client keeps itself. This runs once a day and after a calibration."
    }
}
