import SwiftUI

let shortLimit = ink(0x4D94F0, 0x1F6FD1)
let someLimit = ink(0xD957A8, 0xC2348C)
// Text needs more contrast with the page than a line.
private let shortLimitText = ink(0x75AEFF, 0x125FB9)
private let someLimitText = ink(0xF481C5, 0xA82478)

struct UsageActions: View {
    @ObservedObject var m: AppState

    var body: some View {
        HStack(spacing: 8) {
            Segments(items: UsageUnit.allCases.map(\.rawValue), value: Binding(
                get: { m.view.usageUnit.rawValue },
                set: { m.view.usageUnit = .init(rawValue: $0) ?? .tokens }))
                .accessibilityLabel("Unit")
            HStack(spacing: 6) {
                Image(systemName: "chart.line.uptrend.xyaxis")
                Text("7d estimate")
            }.font(.system(size: 12, weight: .semibold)).fixedSize()
                .foregroundStyle(gold)
                .help("7-day limit estimated from the preceding 72 hours")
        }
    }
}

struct UsagePage: View {
    @ObservedObject var m: AppState
    @ObservedObject private var store: LimitsStore
    @StateObject private var tip = HoverTip()
    @State private var all = false
    @State private var expanded = Set<String>()
    @Environment(\.dashboardActive) private var active

    init(m: AppState) {
        self.m = m
        store = m.limits
    }

    var body: some View {
        GeometryReader { geo in
            if let report = store.report {
                if report.agents.isEmpty {
                    Blank(
                        title: "No limits yet",
                        reason: "The agents are asked every few minutes while they work. Their answers appear here.",
                        icon: "chart.line.downtrend.xyaxis"
                    ).frame(maxHeight: .infinity)
                } else {
                    page(report, geo.size).coordinateSpace(.named(HoverTip.space))
                        .overlay { HoverTipLayer(tip: tip) }
                }
            } else if let issue = store.issue {
                Blank(title: "Could not read the limits", reason: issue, icon: "exclamationmark.triangle")
                    .frame(maxHeight: .infinity)
            } else {
                ProgressView("Reading the limits…").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        // Overview shows the same answers, so both pages ask together.
        .task(id: active && !m.paused) {
            if active && !m.paused {
                await m.limitsRefresh.keepCurrent(m.host, m.refresh)
            }
        }
        .onDisappear { store.zoom.cancel() }
    }

    struct Columns {
        let summary, estimate, gap, keyGap: CGFloat
        init(width: CGFloat) {
            summary = min(228, max(184, width * 0.18))
            estimate = min(270, max(LimitSize.width, width * 0.19))
            gap = min(22, max(12, width * 0.05 - 35))
            keyGap = width < 1050 ? 9 : min(20, max(10, width * 0.015))
        }
    }

    private func page(_ report: LimitsReport, _ size: CGSize) -> some View {
        let axis = UsageTimeline(report, minutes: store.zoom.preview ?? m.view.usageMinutes)
        let columns = Columns(width: size.width)
        let table = LimitTable(report: report, unit: m.view.usageUnit, all: $all, width: size.width)
        let count = CGFloat(report.agents.count)
        let room = size.height - 34 - table.height - count - 1
        let heights = LimitChart.Heights(availableRow: room / count)
        return ScrollViewReader { scroll in
            ScrollView {
                VStack(spacing: 0) {
                    HStack(spacing: columns.gap) {
                        HStack(spacing: 8) {
                            Text("Limits")
                            LiveRangePicker(m: m)
                        }.frame(width: columns.summary, alignment: .leading)
                        LimitKey(unit: m.view.usageUnit, period: axis.barPeriod, gap: columns.keyGap)
                            .frame(maxWidth: .infinity)
                        Color.clear.frame(width: 0.7, height: 0)
                        HStack(spacing: 6) {
                            Text("Estimated 7-day limit")
                            Spacer(minLength: 0)
                            Button {
                                scroll.scrollTo("limit-history", anchor: .top)
                            } label: {
                                HStack(spacing: 5) {
                                    Text("History")
                                    Image(systemName: "chevron.down").font(.system(size: 11))
                                }
                            }.buttonStyle(.plain).foregroundStyle(aqua)
                        }.frame(width: columns.estimate)
                    }.font(.system(size: 12, weight: .medium)).foregroundStyle(secondaryInk)
                        .padding(.horizontal, 19).frame(height: 34).background(secondaryInk.opacity(0.04))
                    ForEach(report.agents) { agent in
                        Hairline()
                        row(agent, report, axis, columns, heights).id(agent.id)
                    }
                    Hairline()
                    // A long history can fill the whole viewport. Keep its title and plan switch in reach.
                    table.id("limit-history")
                }
            }
            .onChange(of: report.agents.map(\.id), initial: true) {
                guard let id = store.focusAccount, report.agents.contains(where: { $0.id == id }) else { return }
                expanded.insert(id)
                scroll.scrollTo(id, anchor: .center)
                store.focusAccount = nil
            }
            .onDisappear { store.focusAccount = nil }
            .onChange(of: all) { _, _ in scroll.scrollTo("limit-history", anchor: .top) }
        }
    }

    private func row(
        _ agent: LimitsReport.Agent, _ report: LimitsReport, _ axis: UsageTimeline,
        _ columns: Columns, _ heights: LimitChart.Heights
    ) -> some View {
        let previous = !agent.left.contains(where: \.main)
        let folded = previous && !expanded.contains(agent.id)
        let compact = heights.inset == 5
        return HStack(spacing: columns.gap) {
            LimitSummary(agent: agent, axis: axis, compact: compact, folded: folded)
                .frame(width: columns.summary, alignment: .leading)
            if folded {
                toggle(agent.id, folded: true).frame(maxWidth: .infinity)
            } else {
                LimitChart(agent: agent, report: report, axis: axis, unit: m.view.usageUnit, tip: tip, heights: heights)
                    .background {
                        TimelineWheel { delta, precise in
                            store.zoom.scroll(delta, precise: precise, in: m)
                        }
                    }
                    .simultaneousGesture(
                        MagnifyGesture(minimumScaleDelta: 0.005)
                            .onChanged { value in store.zoom.magnify(value.magnification, from: m.minutes) }
                            .onEnded { _ in store.zoom.finish(in: m) })
            }
            Hairline(vertical: true)
            VStack(alignment: .leading, spacing: 4) {
                LimitSize(
                    agent: agent, unit: m.view.usageUnit, computers: report.computers ?? [],
                    noMatch: report.noMatch, compact: compact)
                if previous && !folded { toggle(agent.id, folded: false) }
            }.frame(width: columns.estimate, alignment: .leading)
        }.fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 19).padding(.vertical, heights.inset)
    }

    private func toggle(_ id: String, folded: Bool) -> some View {
        Button {
            if folded { expanded.insert(id) } else { expanded.remove(id) }
        } label: {
            Label(folded ? "Show previous usage" : "Hide previous usage", systemImage: folded ? "chevron.right" : "chevron.down")
                .font(.system(size: 12)).foregroundStyle(aqua).frame(minHeight: 24)
        }.buttonStyle(.plain)
    }
}

// Explains line styles and bars; the charts name each line themselves.
struct LimitKey: View {
    let unit: UsageUnit
    let period: String
    var gap: CGFloat = 20

    var body: some View {
        HStack(spacing: gap) {
            mark("Reported", 2)
            mark("Estimated", 2, dash: [5, 3]).help("Filled in from the tokens used between two reports")
            mark("Even pace", 1.3, dash: [1.5, 3.5])
            HStack(spacing: 6) {
                HStack(alignment: .bottom, spacing: 1.5) {
                    ForEach([4.0, 10, 6], id: \.self) { Rectangle().frame(width: 4, height: $0) }
                }.foregroundStyle(aqua).frame(width: 18)
                Text((unit == .tokens ? "Tokens" : "API value") + " per " + period)
            }
        }.hintLabel().lineLimit(1).fixedSize()
    }

    private func mark(_ name: String, _ width: CGFloat, dash: [CGFloat] = []) -> some View {
        HStack(spacing: 6) {
            Path {
                $0.move(to: CGPoint(x: 0, y: 4))
                $0.addLine(to: CGPoint(x: 18, y: 4))
            }.stroke(secondaryInk, style: StrokeStyle(lineWidth: width, dash: dash)).frame(width: 18, height: 8)
            Text(name)
        }
    }
}

extension LimitsReport.Left {
    // Beside the limits of the main models, only the period is new. The others are weekly unless they say so.
    func name(beside main: String) -> String {
        let period = limitPeriod(minutes)
        guard models != main else { return period }
        let family = models.replacing(" models", with: "").replacing(" and ", with: ", ")
        return minutes == 10_080 ? family : family + " " + period
    }
    func color(beside others: String) -> Color {
        main ? mainColor : models == others ? shortLimit : someLimit
    }
    func textColor(beside others: String) -> Color {
        main ? mainColor : models == others ? shortLimitText : someLimitText
    }
    private var mainColor: Color { used >= 80 ? danger : primaryInk }
}

struct LimitSummary: View {
    static let width: CGFloat = 196
    let agent: LimitsReport.Agent
    let axis: UsageTimeline
    var compact = false
    var folded = false
    @State private var showingChange = false

    var body: some View {
        let main = agent.left.first { $0.main }
        VStack(alignment: .leading, spacing: compact ? 2 : 4) {
            HStack(spacing: 8) {
                SessionIcon(app: agent.app, size: 22)
                Text(agentName(agent.app)).font(.system(size: 14, weight: .semibold)).fixedSize()
                Text(planName(agent.plan, app: agent.app)).font(.system(size: 11.5, weight: .medium)).foregroundStyle(secondaryInk)
            }
            if !agent.account.isEmpty || !agent.signed {
                let name = accountName(agent.account)
                Text(name).hintLabel().truncationMode(.middle).textSelection(.enabled).help(name)
            }
            if let origin = main?.origin ?? agent.origin {
                let time = (main?.asOf ?? agent.asOf).map { " · " + usageMoment($0) } ?? ""
                Text(origin.name + time).hintLabel().lineLimit(1).help(origin.name + time)
            }
            if let behind = agent.behind {
                Text(behind).font(.system(size: 12)).foregroundStyle(gold).lineLimit(nil)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if !agent.signed { Text("Not signed in now").font(.system(size: 12)).foregroundStyle(gold) }
            if let main {
                HStack(alignment: .firstTextBaseline, spacing: 5) {
                    Text(percentText(main.share)).font(.system(size: compact ? 22 : 25, weight: .semibold)).monospacedDigit()
                        .foregroundStyle(main.color(beside: main.models))
                    Text(main.models.isEmpty ? "left" : main.models.replacing(" Models", with: "") + " left")
                        .font(.system(size: 13, weight: .medium)).foregroundStyle(secondaryInk)
                }.padding(.top, compact ? 2 : 4)
                if let resets = main.resets {
                    let date = resets > axis.end ? " · " + shortDay(Date(ms: resets)) : ""
                    Text("Resets in " + timeLeft(resets - axis.now) + date).hintLabel().help(stamp(resets))
                }
            } else if !folded {
                Text("Not reported since the last reset").hintLabel().padding(.top, 4)
            }
            if let change = agent.change, let current = agent.running {
                Button { showingChange = true } label: {
                    HStack(spacing: 4) {
                        Text(change.label)
                        Image(systemName: "chevron.right").font(.system(size: 11, weight: .semibold))
                    }.font(.system(size: 12, weight: .semibold)).foregroundStyle(mauve).frame(minHeight: 21)
                }.buttonStyle(.plain)
                    .accessibilityLabel(change.transition(agent.app) + " · " + change.label)
                    .sheet(isPresented: $showingChange) {
                        PlanChangeDetail(agent: agent, change: change, current: current)
                    }
            }
            let others = agent.left.filter { !$0.main }
            if !others.isEmpty {
                Hairline().padding(.vertical, compact ? 1 : 3)
                ForEach(others.indices, id: \.self) { other(others[$0], main?.models ?? "") }
            }
            if !agent.credits.isEmpty { credit }
            if let issue = agent.issue {
                Label(issue, systemImage: "exclamationmark.triangle.fill").font(.system(size: 12))
                    .foregroundStyle(gold).help("Last refresh failed. Showing previous values.")
            }
            Spacer(minLength: 0)
        }.lineLimit(1)
    }

    private func other(_ left: LimitsReport.Left, _ main: String) -> some View {
        HStack(spacing: 6) {
            Capsule().fill(left.color(beside: main)).frame(width: 12, height: 2.5)
            Text(left.name(beside: main)).foregroundStyle(secondaryInk)
            Spacer(minLength: 4)
            Text(percentText(left.share)).fontWeight(.semibold).monospacedDigit().fixedSize()
            if let resets = left.resets {
                Text(timeLeft(resets - axis.now)).foregroundStyle(secondaryInk).monospacedDigit().fixedSize()
            }
        }.font(.system(size: 12)).help(left.resets.map { "Resets \(weekday($0)) \(clockTime($0, seconds: false))" } ?? "")
    }

    private var credit: some View {
        let next = agent.credits.compactMap(\.expires).min()
        let title = agent.credits[0].title.lowercased()
        let count = agent.credits.count
        return Label {
            Text("\(count) \(title)\(count == 1 ? "" : "s")" + (next.map { " · until " + weekday($0) } ?? ""))
        } icon: {
            Image(systemName: "ticket")
        }.font(.system(size: 12)).foregroundStyle(gold).padding(.top, 2)
            .help(next.map { "You can use it once. It ends \(stamp($0))." } ?? "You can use it once.")
    }
}

struct UsageFooter: View {
    @ObservedObject var store: LimitsStore
    let refresh: () -> Void

    var body: some View {
        if let report = store.report {
            UpdatedButton(time: report.now, refresh: refresh).fixedSize()
            // With the tokens of another computer the note would not be true.
            if (report.scope?.computers.count ?? report.computers?.count ?? 0) < 2 {
                Text("Usage on computers without agentsDash makes the full limit look smaller.")
                    .hintLabel().lineLimit(1).layoutPriority(-1)
            }
            RefreshIssue(reason: store.issue)
        }
    }
}
