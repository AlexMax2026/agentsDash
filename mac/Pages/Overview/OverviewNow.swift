import SwiftUI

// Fill shows remaining allowance. The tick shows time until reset.
struct OverviewLimits: View {
    let limits: [String: ClientLimits]
    // Empty while only this Mac is known.
    let computers: [Computer]
    let now: Int
    let tip: HoverTip
    let margin: CGFloat
    let narrow: Bool
    var otherAccounts: [OverviewReport.OtherAccount] = []
    var showAccount: ((String) -> Void)?

    struct Columns {
        let small: Bool
        let inset, gap, period, named: CGFloat
        var nameSize: CGFloat { small ? 11 : 11.5 }
        var shareSize: CGFloat { small ? 11 : 12.5 }
        var space: CGFloat { small ? 1 : 3 }

        init(available: CGFloat, margin: CGFloat, gap most: CGFloat) {
            // Borrow only the inset needed to fit two periods, a model and three full percentages.
            let compact: (period: CGFloat, named: CGFloat) = (50, 74)
            let minimum = compact.period * 2 + compact.named + 2 * 4
            inset = min(margin, max(8, (available - minimum) / 2))
            let width = available - 2 * inset
            small = width < 202
            let least: (period: CGFloat, named: CGFloat) = small ? compact : (56, 82)
            gap = min(most, max(0, (width - least.period * 2 - least.named) / 2))
            let room = max(0, width - gap * 2)
            named = min(room, max(room / 3, least.named))
            period = (room - named) / 2
        }
    }

    private var apps: [String] {
        inAgentOrder(agentApps + limits.keys)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Usage").font(.system(size: 14, weight: .semibold))
                Text("Account").hintLabel()
                Spacer()
                Text("% left").hintLabel()
            }.frame(height: 27).padding(.horizontal, margin)
            VStack(spacing: 0) {
                ForEach(apps, id: \.self) { app in
                    let gap: CGFloat = margin < 14 ? 5 : narrow ? 7 : 13
                    let icon: CGFloat = margin < 14 ? 18 : narrow ? 20 : 22
                    Spacer(minLength: 0)
                    GeometryReader { geo in
                        let columns = Columns(available: geo.size.width - icon - gap, margin: margin, gap: gap)
                        let bars = limits[app]?.bars ?? [nil, nil, nil]
                        HStack(spacing: gap) {
                            SessionIcon(app: app, size: icon)
                            HStack(spacing: columns.gap) {
                                ForEach(0..<3, id: \.self) { i in
                                    Group {
                                        if let item = bars[i] {
                                            bar(app, item, columns)
                                        } else if i == 0, bars.allSatisfy({ $0 == nil }) {
                                            missing(app)
                                        } else {
                                            Color.clear
                                        }
                                    }.frame(width: i == 2 ? columns.named : columns.period)
                                }
                            }
                        }.padding(.horizontal, columns.inset)
                    }.frame(height: 25)
                }
                Spacer(minLength: 0)
            }
            if !otherAccounts.isEmpty {
                HStack(spacing: 4) {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(otherAccounts.prefix(2), id: \.id) { account in
                            let label = account.label(computers)
                            Button(label) { showAccount?(account.id) }
                                .buttonStyle(.plain).lineLimit(1).help(label).truncationMode(.tail)
                        }
                    }
                    if otherAccounts.count > 2 {
                        Menu("+\(otherAccounts.count - 2)") {
                            ForEach(otherAccounts.dropFirst(2), id: \.id) { account in
                                Button(account.label(computers)) { showAccount?(account.id) }
                            }
                        }.menuStyle(.borderlessButton).fixedSize()
                    }
                }.font(.system(size: 11.5, weight: .medium)).foregroundStyle(aqua).padding(.horizontal, margin)
            }
        }
    }

    private func rows(_ limit: LimitBar.Limit) -> [(String, String)] {
        var rows = [("Left", share(limit))]
        if let resets = limit.resetsIn { rows.append(("Resets in", timeLeft(resets))) }
        if limit.rest != nil {
            rows.append(("At this pace", limit.emptyIn.map { $0 > 0 ? "runs out in " + timeLeft($0) : "used up by now" }
                ?? "lasts until reset"))
        }
        return rows
    }

    private func share(_ limit: LimitBar.Limit) -> String { "\(Int((limit.left * 100).rounded()))%" }

    // An app that does not answer can have told this days ago.
    private func moment(_ time: Int) -> String {
        (now - time > 86_400_000 ? weekday(time) + " " : "") + clockTime(time, seconds: false)
    }

    func reported(_ limit: LimitBar.Limit) -> String {
        let time = moment(limit.asOf ?? limit.time)
        guard let name = limit.origin?.name ?? computers.first(where: { $0.id == limit.computer })?.name else { return time }
        return time + " on " + name
    }

    private func content(_ app: String, _ bar: LimitBar) -> HoverTip.Content {
        func title(_ parts: String...) -> String { parts.filter { !$0.isEmpty }.joined(separator: " · ") }
        let told = ("Reported at", reported(bar.shown))
        if bar.limits.count == 1 {
            let limit = bar.shown
            return .init(title(agentName(app), limit.models, limitPeriod(limit.minutes)), rows(limit) + [told])
        }
        return .init(title(agentName(app), bar.models ?? ""), bar.limits.map { limit in
            let period = limitPeriod(limit.minutes)
            let name = bar.models == nil ? title(limit.models, period) : period
            return (name, share(limit) + " left" + (limit.resetsIn.map { ", resets in " + timeLeft($0) } ?? ""))
        } + [told])
    }

    private func bar(_ app: String, _ bar: LimitBar, _ columns: Columns) -> some View {
        let limit = bar.shown
        let color = switch limit.state {
        case .enough: aqua
        case .short: gold
        case .critical: danger
        }
        let content = content(app, bar)
        return VStack(spacing: 5) {
            HStack(alignment: .firstTextBaseline, spacing: 0) {
                Text(bar.title).font(.system(size: columns.nameSize, weight: .semibold))
                Spacer(minLength: columns.space)
                Text(share(limit)).font(.system(size: columns.shareSize, weight: .semibold)).monospacedDigit()
            }.lineLimit(1)
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(secondaryInk.opacity(0.18))
                    // The last percent stays visible.
                    Capsule().fill(color).frame(width: limit.left > 0 ? max(4, geo.size.width * limit.left) : 0)
                    if let rest = limit.rest {
                        RoundedRectangle(cornerRadius: 1).fill(primaryInk).frame(width: 2, height: 11)
                            .background { RoundedRectangle(cornerRadius: 2).fill(pane).padding(-1.5) }
                            .offset(x: geo.size.width * rest - 1)
                    }
                }.frame(height: 7)
            }.frame(height: 7)
        }.contentShape(Rectangle()).tip(tip) { content }
            .accessibilityElement(children: .ignore).accessibilityLabel("\(agentName(app)) \(bar.title) limit")
            .accessibilityValue(content.rows.map { "\($0.name) \($0.value)" }.joined(separator: ", "))
    }

    private func missing(_ app: String) -> some View {
        let agent = agentName(app)
        // Codex reports with its replies. The others are asked.
        let reason = limits[app] == nil && app != "Codex" ? "Asking \(agent)…" : limits[app]?.issue ?? "Not reported"
        return VStack(alignment: .leading, spacing: 5) {
            Text("–").font(.system(size: 11.5)).foregroundStyle(secondaryInk)
            Line().stroke(line, style: StrokeStyle(lineWidth: 7, dash: [4, 4])).frame(height: 7)
        }.contentShape(Rectangle()).tip(tip) { .init(agent, [("Limit", reason)]) }
            .accessibilityElement(children: .ignore).accessibilityLabel(agent + " limit").accessibilityValue(reason)
    }

    private struct Line: Shape {
        func path(in rect: CGRect) -> Path {
            Path { path in
                path.move(to: CGPoint(x: rect.minX, y: rect.midY))
                path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
            }
        }
    }
}

struct OverviewLive: View {
    let report: OverviewReport
    let selection: OverviewSelection
    private var unit: String {
        switch selection.metric {
        case .tokens: " tok/min"
        case .requests: " msg/min"
        case .cost, .data: "/min"
        }
    }
    private func rateText(_ value: Double) -> String {
        if selection.metric == .requests && value.truncatingRemainder(dividingBy: 1) != 0 {
            return value.formatted(.number.precision(.fractionLength(1)))
        }
        return selection.metric.text(value)
    }
    private func perMinute(_ value: Double) -> String { rateText(value) + unit }
    let tip: HoverTip
    @ObservedObject var cursor: HourCursor
    let margin: CGFloat
    let header: HourHeader
    let open: () -> Void

    private var point: Int { cursor.point ?? (OverviewPace.points - 1) }

    var body: some View {
        let pace = report.activity[selection].pace
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                PageLink(title: "Live", page: .monitor, open: open)
                if let behind = report.behind, let label = behind.label, let time = behind.time {
                    ViewThatFits(in: .horizontal) {
                        Text(label).fixedSize()
                        Text(time).fixedSize()
                    }.font(.system(size: 11.5)).foregroundStyle(gold).help(label)
                }
                Spacer(minLength: 0)
                rate(pace)
            }.frame(height: header.titleHeight)
            legend(pace).frame(height: header.legendHeight)
            GeometryReader { geo in
                let plan = HourPlot(size: geo.size, top: pace.peak?.value ?? 1)
                let origin = geo.frame(in: .named(HoverTip.space)).origin
                Button(action: open) {
                    ZStack(alignment: .topLeading) {
                        Canvas { context, _ in draw(pace, plan, in: context) }
                        if pace.now != nil {
                            ForEach(pace.lines) { item in
                                if item.last > 0 {
                                    LiveMark(shape: .beacon, color: item.series.tone.color).frame(width: 20, height: 20)
                                        .position(x: plan.x(OverviewPace.points - 1), y: plan.y(item.last))
                                }
                            }
                        }
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain)
                    .hourTip(tip, cursor, pointAt: plan.point, origin: origin) { content(pace, $0) }
                    .accessibilityLabel("\(selection.metric.title) per minute over the last hour. Open Monitor.")
                    .accessibilityValue(pace.now.map(perMinute) ?? "Unknown")
            }
        }.padding(.leading, 19).padding(.trailing, max(8, 2 * margin - 19)).padding(.top, 11).padding(.bottom, 8)
    }

    // Reserve two rows even on a busy machine. The overflow lists every remaining model.
    private func legend(_ pace: OverviewPace) -> some View {
        let narrow = margin < 19
        let columns = Array(repeating: GridItem(.flexible(minimum: 0), spacing: narrow ? 10 : 16), count: pace.lines.count <= 2 ? 1 : 2)
        let shown = pace.lines.count > 4 ? 3 : pace.lines.count
        return LazyVGrid(columns: columns, alignment: .leading, spacing: 2) {
            ForEach(pace.lines.prefix(shown)) { item in
                HStack(spacing: narrow ? 4 : 5) {
                    Circle().fill(item.series.tone.color).frame(width: narrow ? 6 : 8, height: narrow ? 6 : 8)
                    Text(item.series.name).lineLimit(1)
                    Spacer(minLength: 0)
                    Text(point < pace.known ? rateText(item.values[point]) : "—")
                        .fontWeight(.semibold).monospacedDigit().foregroundStyle(secondaryInk).fixedSize()
                }.frame(height: 14).help(item.id.known)
            }
            if shown < pace.lines.count {
                Text("+\(pace.lines.count - shown) more").foregroundStyle(secondaryInk)
                    .frame(maxWidth: .infinity, alignment: .leading).frame(height: 14)
                    .tip(tip) {
                        .init("More groups", pace.lines.dropFirst(shown).map {
                            ($0.series.name, point < pace.known ? perMinute($0.values[point]) : "Unknown")
                        })
                    }
            }
        }.font(.system(size: narrow ? 11 : 11.5, weight: .medium))
    }

    private func rate(_ pace: OverviewPace) -> some View {
        let value = point < pace.known ? rateText(pace.totals[point]) : "—"
        let unit = Text(self.unit).font(.system(size: 11.5, weight: .medium)).foregroundStyle(secondaryInk)
        return Text("\(Text(value))\(unit)").font(.system(size: 14, weight: .semibold)).monospacedDigit().fixedSize()
            .help(pace.now != nil ? "Average of the last 2 minutes"
                : report.seen == 0 ? "No usage recorded yet"
                : "Data available through \(clockTime(report.seen, seconds: false))")
    }

    private func content(_ pace: OverviewPace, _ point: Int) -> HoverTip.Content {
        let time = clockTime(pace.time(point), seconds: false)
        guard point < pace.known else { return .init(time, [("Usage", "Unknown")]) }
        let rows = pace.lines.map { ($0.series.name, $0.values[point]) }.sorted { $0.1 > $1.1 }
        return .init(time, [("Total", perMinute(pace.totals[point]))] + rows.map { ($0, perMinute($1)) })
    }

    private func draw(_ pace: OverviewPace, _ plan: HourPlot, in context: GraphicsContext) {
        let plot = plan.plot
        plan.drawAxis(pace.time, in: context)
        guard pace.known > 0 else { return }
        for item in pace.lines.reversed() {
            let values = Array(item.values.prefix(pace.known)), color = item.series.tone.color
            let curve = plan.curve(values)
            context.fill(plan.area(under: curve), with: .linearGradient(
                Gradient(colors: [color.opacity(0.22), color.opacity(0)]),
                startPoint: CGPoint(x: 0, y: plot.minY), endPoint: CGPoint(x: 0, y: plot.maxY)))
            context.stroke(
                curve, with: .color(color),
                style: StrokeStyle(lineWidth: 1.7, lineCap: .round, lineJoin: .round))
            if let peak = pace.peak, values[peak.point] == peak.value {
                let center = CGPoint(x: plan.x(peak.point), y: plan.y(peak.value))
                context.fill(Path(ellipseIn: CGRect(x: center.x - 2.3, y: center.y - 2.3, width: 4.6, height: 4.6)),
                             with: .color(color))
            }
        }
        if let peak = pace.peak { plan.drawPeak(rateText(peak.value), at: peak.point, in: context) }
        plan.drawCursor(cursor.point, in: context)
        if let selected = cursor.point, selected < pace.known {
            for item in pace.lines where item.values[selected] > 0 {
                let rect = CGRect(x: plan.x(selected) - 3, y: plan.y(item.values[selected]) - 3, width: 6, height: 6)
                context.fill(Path(ellipseIn: rect), with: .color(item.series.tone.color))
            }
        }
    }
}
