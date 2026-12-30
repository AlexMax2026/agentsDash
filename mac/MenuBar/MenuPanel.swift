import SwiftUI

// Only the open popover asks for quotas. The island requests the smaller live or day response.
struct MenuSummary: Decodable, Sendable {
    let limits: [String: ClientLimits]?
    let pace: OverviewPace?
    let behind: [LiveReport.Behind]?
    let hours: [String: [Int]]?

    enum Mode: String { case panel, live, day }

    static func read(_ mode: Mode) async throws -> Self {
        var args = ["menu-summary", mode.rawValue]
        if mode == .day { args.append(try jsonArg(HistoryRange.day.edges(at: .now))) }
        return try await Bridge.shared.fetch(Self.self, args)
    }
}

struct MenuPanel: View {
    let navigate: (String) -> Void
    let resize: (CGSize) -> Void
    @State private var report: MenuSummary?
    @State private var expanded: String?
    @State private var failed = false

    var body: some View {
        VStack(spacing: 6) {
            HStack(spacing: 10) {
                link("Quota left", "usage").frame(width: 96, alignment: .leading)
                ForEach(["5h", "7d"], id: \.self) { period in
                    Text(period).foregroundStyle(secondaryInk).frame(maxWidth: .infinity, alignment: .trailing)
                }
            }.help("Marks show the time left until reset")
            VStack(spacing: 0) {
                ForEach(["Claude Code", "Codex", "agy"], id: \.self) { app in
                    if app != "Claude Code" { Divider() }
                    account(app, report?.limits?[app])
                }
            }
            Divider()
            if let pace = report?.pace {
                MenuLive(pace: pace, behind: report?.behind?.label, open: navigate)
            } else {
                Text(failed ? "Could not read local activity" : "Reading activity…")
                    .foregroundStyle(secondaryInk).frame(height: 105)
            }
        }
        .font(.system(size: 11.5, weight: .medium)).monospacedDigit().foregroundStyle(primaryInk)
        .buttonStyle(.plain).padding(.horizontal, 12).padding(.vertical, 10)
        .frame(width: 304).fixedSize(horizontal: false, vertical: true)
        .onGeometryChange(for: CGSize.self) { $0.size } action: { resize($0) }
        .task {
            while !Task.isCancelled {
                do {
                    let next = try await MenuSummary.read(.panel)
                    try Task.checkCancellation()
                    report = next
                    failed = false
                } catch {
                    if Task.isCancelled { return }
                    report = nil
                    failed = true
                }
                try? await Task.sleep(for: .seconds(15))
            }
        }
    }

    private func link(_ name: String, _ page: String) -> some View {
        Button { navigate(page) } label: {
            Label(name, systemImage: "arrow.up.right").labelStyle(.titleAndIcon)
                .font(.system(size: 12.5, weight: .semibold))
        }
    }

    private func account(_ app: String, _ client: ClientLimits?) -> some View {
        let bars = (client?.bars ?? []).prefix(2).compactMap { $0?.shown }
        let periods = [300, 10_080]
        let shown = expanded == app
        return Button {
            expanded = shown ? nil : app
        } label: {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 10) {
                    HStack(spacing: 5) {
                        SessionIcon(app: app, size: 16)
                        Text(agentName(app)).lineLimit(1)
                    }.frame(width: 96, alignment: .leading)
                    ForEach(periods, id: \.self) { minutes in
                        gauge(bars.first { $0.minutes == minutes })
                    }
                }
                if shown {
                    if let plan = client?.plan, !plan.isEmpty {
                        Text(planName(plan, app: app)).foregroundStyle(secondaryInk)
                    }
                    HStack(alignment: .top, spacing: 6) {
                        ForEach(periods, id: \.self) { minutes in
                            forecast(minutes, bars.first { $0.minutes == minutes })
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }.font(.system(size: 11))
                    if let issue = client?.issue { Text(issue).lineLimit(2).foregroundStyle(gold) }
                }
            }.padding(.vertical, 5).contentShape(Rectangle())
        }.help(shown ? "Hide forecast" : "Show reset times and forecast")
    }

    private func color(_ limit: LimitBar.Limit) -> Color {
        switch limit.state {
        case .enough: aqua
        case .short: gold
        case .critical: danger
        }
    }

    private func gauge(_ limit: LimitBar.Limit?) -> some View {
        HStack(spacing: 4) {
            GeometryReader { geo in
                let width = geo.size.width
                Capsule().fill(secondaryInk.opacity(0.18))
                if let limit {
                    Capsule().fill(color(limit)).frame(width: width * limit.left)
                    if let rest = limit.rest {
                        Capsule().fill(primaryInk).frame(width: 2, height: 10)
                            .position(x: width * rest, y: 3)
                    }
                }
            }.frame(height: 6)
            Text(limit.map { "\(Int(($0.left * 100).rounded()))%" } ?? "—")
                .foregroundStyle(limit.map(color) ?? secondaryInk).frame(width: 34, alignment: .trailing)
        }.frame(maxWidth: .infinity)
    }

    private func forecast(_ duration: Int, _ limit: LimitBar.Limit?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            if let limit, let reset = limit.resetsIn {
                Text("\(limitPeriod(duration)) · Resets in \(timeLeft(reset))")
                Text(limit.emptyIn.map { $0 > 0 ? "Empty in ~" + timeLeft($0) : "Used up" } ?? "Lasts until reset")
                    .foregroundStyle(color(limit))
            } else {
                Text("\(limitPeriod(duration)) · " + (limit == nil ? "Not reported" : "Reset unknown"))
            }
        }
    }
}

private struct MenuLive: View {
    let pace: OverviewPace
    // Until when the usage of another computer is known.
    let behind: String?
    let open: (String) -> Void
    @State private var point: Int?
    private var index: Int { point ?? OverviewPace.points - 1 }
    private var shown: Int { pace.lines.count > 4 ? 3 : pace.lines.count }

    private func value(_ values: [Double]) -> String {
        guard index < pace.known, values.indices.contains(index) else { return "—" }
        return compact(Int(values[index].rounded()), digits: 3)
    }

    var body: some View {
        VStack(spacing: 5) {
            HStack(spacing: 5) {
                if pace.now != nil { Circle().fill(aqua).frame(width: 6, height: 6) }
                Button("Live ↗") { open("overview") }.font(.system(size: 12.5, weight: .semibold))
                if point == nil, let behind {
                    Text(behind).lineLimit(1).foregroundStyle(gold)
                } else {
                    Text(point.map { clockTime(pace.time($0), seconds: false) } ?? (pace.now == nil ? "No current data" : "1h"))
                        .foregroundStyle(secondaryInk)
                }
                Spacer()
                Text(value(pace.totals)).font(.system(size: 16, weight: .semibold))
                Text("tok/min").foregroundStyle(secondaryInk)
            }.help("All models, two-minute average")
            GeometryReader { geo in
                Canvas { context, size in
                    let high = max(1, pace.peak?.value ?? 0)
                    let step = size.width / CGFloat(OverviewPace.points - 1)
                    for line in pace.lines.reversed() where pace.known > 0 {
                        var path = Path()
                        for (i, rate) in line.values.prefix(pace.known).enumerated() {
                            let p = CGPoint(x: CGFloat(i) * step, y: 1 + (size.height - 2) * (1 - rate / high))
                            if i == 0 { path.move(to: p) } else { path.addLine(to: p) }
                        }
                        let color = line.series.tone.color
                        var area = path
                        area.addLine(to: CGPoint(x: CGFloat(pace.known - 1) * step, y: size.height))
                        area.addLine(to: CGPoint(x: 0, y: size.height))
                        area.closeSubpath()
                        context.fill(area, with: .linearGradient(
                            Gradient(colors: [color.opacity(0.25), color.opacity(0)]),
                            startPoint: .zero, endPoint: CGPoint(x: 0, y: size.height)))
                        context.stroke(path, with: .color(color), lineWidth: 1.5)
                    }
                    if let point {
                        let cursor = CGRect(x: step * CGFloat(point), y: 0, width: 1, height: size.height)
                        context.fill(Path(cursor), with: .color(primaryInk))
                    }
                }.contentShape(Rectangle()).onContinuousHover { phase in
                    switch phase {
                    case .active(let p):
                        let last = OverviewPace.points - 1
                        point = min(last, max(0, Int((p.x / max(1, geo.size.width) * CGFloat(last)).rounded())))
                    case .ended: point = nil
                    }
                }
            }.frame(height: 50).focusable()
                .onKeyPress(keys: [.leftArrow, .rightArrow, .home, .end]) { event in
                    let last = OverviewPace.points - 1
                    switch event.key {
                    case .home: point = 0
                    case .end: point = nil
                    case .leftArrow: point = max(0, index - 1)
                    case .rightArrow: point = min(last, index + 1)
                    default: return .ignored
                    }
                    return .handled
                }
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 18), GridItem(.flexible())], spacing: 2) {
                ForEach(pace.lines.prefix(shown)) { line in
                    HStack(spacing: 4) {
                        Circle().fill(line.series.tone.color).frame(width: 6, height: 6)
                        Text(line.series.name).lineLimit(1).foregroundStyle(secondaryInk)
                        Spacer(minLength: 0)
                        Text(value(line.values)).fixedSize()
                    }.font(.system(size: 11)).help(line.id)
                }
                if pace.lines.count > shown {
                    Text("+\(pace.lines.count - shown) more").foregroundStyle(secondaryInk)
                        .help(pace.lines.dropFirst(shown).map { $0.series.name + " " + value($0.values) }.joined(separator: "\n"))
                }
            }
        }
    }
}
