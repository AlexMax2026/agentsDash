import SwiftUI

struct BoardPanel: View {
    // The headings leave this room to the names of the charts, such as Local.
    static let names: CGFloat = 44
    let time: LiveTime
    let usage: LiveUsage
    let axis: TimeAxis
    let layout: BoardLayout
    let pointer: BoardPointer
    @Binding var lit: TrackKey?
    var paired = false
    var behind = [LiveReport.Behind]()

    private var stale: Bool { axis.clock.stale }

    var body: some View {
        HStack(alignment: .top, spacing: layout.gap) {
            headings.frame(width: layout.name, alignment: .leading)
            charts.frame(width: axis.width)
            sums.frame(width: layout.side)
        }.padding(.horizontal, BoardLayout.margin).frame(height: layout.panel)
            .background(secondaryInk.opacity(0.04))
    }

    private var headings: some View {
        let verdict = time.heading(at: axis.clock)
        return VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 2) {
                Text(paired ? "Bottleneck · Local" : "Bottleneck").foregroundStyle(secondaryInk)
                HStack(spacing: 7) {
                    if let key = verdict.key { TrackSwatch(key: key) }
                    Text(verdict.title).font(.system(size: 16, weight: .semibold)).minimumScaleFactor(0.75)
                        .foregroundStyle(stale ? secondaryInk : primaryInk)
                }
                // Zero before the collector has run for the first time.
                Text(stale && axis.clock.seen > 0 ? "As of " + clockTime(axis.clock.seen) : verdict.note)
                    .foregroundStyle(secondaryInk)
            }.help("Main bottleneck in the last \(usage.length). Usual is the 7-day share.")
            Spacer(minLength: 0)
            VStack(alignment: .leading, spacing: 2) {
                Text("All sessions · " + usage.length).foregroundStyle(secondaryInk)
                HStack(spacing: 5) {
                    Text((usage.priced && usage.total > 0 ? "≈ " : "") + usage.text(usage.total))
                        .font(.system(size: 22, weight: .semibold)).minimumScaleFactor(0.6)
                        .foregroundStyle(stale ? secondaryInk : primaryInk)
                    Spacer(minLength: 0)
                    Text(usage.priced ? "API value" : "Tokens").foregroundStyle(secondaryInk).fixedSize()
                }
                // Without the last minutes of a computer, the comparison would be too low.
                Text(behind.label ?? usage.comparison).foregroundStyle(behind.isEmpty ? secondaryInk : gold)
                    .help(usageHelp)
            }
        }.font(.system(size: 11.5)).monospacedDigit().lineLimit(1).padding(.top, 6).padding(.bottom, 8)
            .padding(.trailing, Self.names)
    }

    private var usageHelp: String {
        let missing = behind.label.map { $0 + ". Later usage there is not here yet.\n" } ?? ""
        let text = missing + "All sessions and subagents in the last \(usage.length). The 7-day median covers active periods of the same length. The dashed line marks the median per bar."
        guard usage.unpriced > 0 else { return text }
        return text + " Without a list price: \(countLabel(usage.unpriced, "model call"))."
    }

    private var charts: some View {
        let top: CGFloat = 8, tall = ((layout.panel - 40) * 0.4).rounded()
        let middle = top + (tall * 0.66).rounded()
        let head = top + tall + 26, height = layout.panel - head - 9
        let y = { (value: Double) in head + height * (1 - value / usage.top) }
        return ZStack(alignment: .topLeading) {
            Canvas { context, size in
                draw(work: context, top: top, middle: middle, bottom: top + tall)
                context.fill([CGRect(x: 0, y: head + height, width: size.width, height: 0.7)], line)
                for column in usage.columns {
                    guard let place = place(column.start) else { continue }
                    var base = 0.0
                    for part in column.parts {
                        let (low, high) = (y(base), y(base + part.value))
                        // A thin gap keeps two models apart without touching the smallest parts.
                        let gap = base > 0 && low - high > 3 ? 0.8 : 0
                        context.fill(
                            [CGRect(x: place.left, y: high, width: place.width, height: max(1, low - high - gap))],
                            part.model.tone.color)
                        base += part.value
                    }
                }
                if let usual = usage.usual?.column {
                    let level = Path { path in
                        path.move(to: CGPoint(x: 0, y: y(usual)))
                        path.addLine(to: CGPoint(x: size.width, y: y(usual)))
                    }
                    context.stroke(level, with: .color(secondaryInk), style: StrokeStyle(lineWidth: 1.2, dash: [4, 3]))
                }
                context.unknown(after: axis, height: size.height)
            }.accessibilityHidden(true)
            UsageLegend(usage: usage).frame(width: axis.width, alignment: .leading).padding(.top, top + tall + 6)
            name("Server", at: (top + middle) / 2)
            name("Local", at: (middle + top + tall) / 2 + 2)
            if let usual = usage.usual?.column { name("median", at: y(usual)) }
        }.overlay { TrackHover(target: .charts, pointer: pointer) }
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Session waits and model usage over time")
    }

    private func name(_ name: String, at y: CGFloat) -> some View {
        Text(name).font(.system(size: 11)).foregroundStyle(secondaryInk).fixedSize()
            .frame(width: 0, alignment: .trailing).position(x: -5, y: y)
    }

    private func place(_ start: Int) -> (left: CGFloat, width: CGFloat)? {
        let left = max(0, axis.x(start) + 1), right = min(axis.x(start + time.step) - 1, axis.x(axis.clock.seen))
        return right > left ? (left, right - left) : nil
    }

    private func draw(work context: GraphicsContext, top: CGFloat, middle: CGFloat, bottom: CGFloat) {
        let unit = min((middle - top) / max(3, time.peak.server), (bottom - middle) / max(1.5, time.peak.mac))
        context.fill([CGRect(x: 0, y: middle, width: axis.width, height: 0.8)], TrackColor.middle)
        // A zoom-out can preview a much wider window than the 60 columns already loaded.
        let last = max(axis.start, axis.clock.seen) / time.step
        for id in max(axis.start / time.step, last - 60)...last {
            guard let place = place(id * time.step) else { continue }
            let working = time.working(at: id * time.step)
            var y = middle - 0.6
            for wait in [LiveReport.Wait.think, .write, .edit, .answer] where working[wait] * unit >= 0.3 {
                let height = working[wait] * unit
                let bar = CGRect(x: place.left, y: y - height, width: place.width, height: height)
                let color = wait.color.tone(wait.key, lit: lit)
                if wait == .answer { context.outline(bar, color) } else { context.fill([bar], color) }
                y -= height
            }
            let height = working[.run] * unit
            if height >= 0.3 {
                context.fill(
                    [CGRect(x: place.left, y: middle + 1.4, width: place.width, height: height)],
                    LiveReport.Wait.run.color.tone(.wait(.run), lit: lit))
            }
        }
    }

    private var sums: some View {
        let known = LiveReport.Wait.known, shares = time.shares ?? known.map { _ in 0 }
        let whole = percentages(shares), widest = max(0.01, (shares + (time.usual ?? [])).max() ?? 0)
        return VStack(spacing: 0) {
            HStack(spacing: 12) {
                Text("Time breakdown").font(.system(size: 13, weight: .semibold)).fixedSize()
                Spacer(minLength: 0)
                Group {
                    if time.usual != nil {
                        HStack(spacing: 5) {
                            Rectangle().fill(primaryInk).frame(width: 1.5, height: 9)
                            Text("usual")
                        }.fixedSize().help("The share over your past 7 days")
                    }
                    if time.sessions > 0 { Text(brief(time.worked) + " in " + countLabel(time.sessions, "session")) }
                }.foregroundStyle(secondaryInk)
            }.frame(height: 18)
            ForEach(Array(known.enumerated()), id: \.element) { i, wait in
                Spacer(minLength: 0)
                SumLine(
                    key: wait.key, name: wait.title, bar: (shares[i] / widest, (time.usual?[i]).map { $0 / widest }),
                    details: time.details(wait), time: time.spent[wait.rawValue], percent: time.shares == nil ? nil : whole[i]
                ).help(wait.note).lights(wait.key, $lit)
            }
            Spacer(minLength: 0)
            SumLine(
                key: .you, name: "User", details: [waits], time: time.waits.total
            ).help("Approvals, questions, and finished turns until your next prompt, up to 45 min each.").lights(.you, $lit)
        }.font(.system(size: 12)).monospacedDigit().lineLimit(1).padding(.top, 8).padding(.bottom, 6)
    }

    private var waits: String {
        guard time.waits.count > 0 else { return "no waits" }
        return countLabel(time.waits.count, "wait") + ", longest " + brief(time.waits.longest)
    }
}

private struct SumLine: View {
    let key: TrackKey
    let name: String
    // Both as parts of the widest one.
    var bar: (now: Double, usual: Double?)?
    let details: [String]
    let time: Int
    var percent: Int?

    var body: some View {
        HStack(spacing: 7) {
            TrackSwatch(key: key)
            Text(name).frame(width: 52, alignment: .leading)
            GeometryReader { geo in
                let unit = 0.38 * geo.size.width
                let now = (bar?.now ?? 0) * unit, usual = (bar?.usual ?? 0) * unit
                ZStack(alignment: .leading) {
                    if case .wait(let wait) = key {
                        UnevenRoundedRectangle(bottomTrailingRadius: 2, topTrailingRadius: 2).fill(wait.color)
                            .frame(width: max(1, now), height: 9)
                    }
                    if bar?.usual != nil {
                        Rectangle().fill(primaryInk).frame(width: 1.5, height: 14).offset(x: usual)
                    }
                    ViewThatFits(in: .horizontal) {
                        ForEach(details, id: \.self) { Text($0) }
                    }.font(.system(size: 11.5)).foregroundStyle(secondaryInk)
                        .padding(.leading, bar == nil ? 0 : max(now, usual) + 8)
                }.frame(width: geo.size.width, height: geo.size.height, alignment: .leading)
            }
            Text(brief(time)).fixedSize()
            Text(percent.map { "\($0)%" } ?? "").fontWeight(.semibold).frame(width: 34, alignment: .trailing)
        }.frame(height: 18).accessibilityElement(children: .combine)
    }
}

struct UsageLegend: View {
    let usage: LiveUsage

    var body: some View {
        ViewThatFits(in: .horizontal) {
            ForEach((1...max(1, usage.models.count)).reversed(), id: \.self) { keys($0) }
        }.font(.system(size: 11.5))
    }

    private func keys(_ count: Int) -> some View {
        HStack(spacing: 14) {
            ForEach(usage.leading(count), id: \.name) { model in
                HStack(spacing: 5) {
                    Circle().fill(model.tone.color).frame(width: 8, height: 8)
                    Text(ModelFamily.shortName(model.name).known)
                    if model.total > 0 {
                        Text(usage.text(model.total)).foregroundStyle(secondaryInk).monospacedDigit()
                    }
                }
            }
            if count < usage.models.count {
                Text("\(usage.models.count - count) more").foregroundStyle(secondaryInk)
            }
        }.fixedSize()
    }
}
