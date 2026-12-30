import SwiftUI

// The sampler delivers about twelve readings per minute. Moving the cursor only updates the
// readouts and marks. It does not regroup the samples or recalculate hourly peaks.
struct OverviewMac: View {
    @ObservedObject var store: MacStore
    @ObservedObject var helper: PowerHelper
    let end: Int
    let tip: HoverTip
    let cursor: HourCursor
    let column, margin: CGFloat
    let header: HourHeader
    let openSettings: () -> Void

    var body: some View {
        let hour = MacHour(store.readings, end: end)
        MacPanels(
            hour: hour, power: HourBars(.power, hour), disk: HourBars(.disk, hour), network: HourBars(.network, hour),
            poweredApps: hour.poweredApps, tip: tip, cursor: cursor, column: column, margin: margin, header: header,
            setup: PowerSetup(helper.status), openSettings: openSettings
        ).onChange(of: store.readings.last?.time, initial: true) { helper.refresh(store.readings) }
    }
}

// What the user can do in Settings to see watts per agent. Nil once they work, or on a copy that cannot ask.
enum PowerSetup: String {
    case allow = "Allow", approve = "Approve", repair = "Repair"

    init?(_ status: PowerHelper.Status) {
        switch status {
        case .absent, .failed: self = .allow
        case .waiting: self = .approve
        case .silent: self = .repair
        case .on, .unavailable: return nil
        }
    }
    var title: String { rawValue + " power per agent" }
}

private func percent(_ share: Double) -> String { "\(Int((share * 100).rounded()))%" }
private func watts(_ value: Double) -> String { value.formatted(.number.precision(.fractionLength(1))) + " W" }

private struct MacPanels: View {
    let hour: MacHour
    let power, disk, network: HourBars
    let poweredApps: [String]
    let tip: HoverTip
    @ObservedObject var cursor: HourCursor
    let column, margin: CGFloat
    let header: HourHeader
    let setup: PowerSetup?
    let openSettings: () -> Void

    private var small: Bool { margin < 19 }
    private var gap: CGFloat { small ? 16 : 20 }
    private var width: CGFloat { column - margin * 2 }
    private var half: CGFloat { (width - gap) / 2 }
    private var titleFont: Font { .system(size: small ? 12 : 12.5, weight: .semibold) }
    private var rowSize: CGFloat { width < 276 ? 11 : 11.5 }
    private var trackHeight: CGFloat { min(13, max(9, header.pageHeight * 0.0155)) }
    private var capacity: Double { Double(ProcessInfo.processInfo.physicalMemory) }
    private var minute: MacHour.Minute? {
        if let point = cursor.point { return hour.minutes[point] }
        return hour.now
    }
    private var sample: MacReading? { minute?.snapshot }

    var body: some View {
        HStack(spacing: 0) {
            panel {
                gauge("CPU", value: minute.map { percent($0.cpu) }, share: minute?.cpu, scale: .processor)
                    .tip(tip) { cpuTip }
                gauge("GPU", value: sample?.gpu.map(percent), share: sample?.gpu, scale: .processor,
                      subtitle: sample?.gpuMemory.map(gigabytes))
                    .tip(tip) {
                        .init("GPU", [("Busy", sample?.gpu.map(percent) ?? "Not measured"),
                                      ("Memory in use", sample?.gpuMemory.map(gigabytes) ?? "Not measured")])
                    }
            } plots: {
                chart(power)
            }
            Hairline(vertical: true)
            panel {
                gauge("Memory", value: sample.map { gigabytes($0.memory) }, share: sample.map { $0.memory / capacity },
                      scale: .memory, short: "Mem")
                    .tip(tip) { memoryTip }
                pressure
            } plots: {
                chart(disk).frame(width: half)
                chart(network).frame(width: half)
            }
        }.lineLimit(1)
    }

    private func panel<Meters: View, Plots: View>(
        @ViewBuilder meters: () -> Meters, @ViewBuilder plots: () -> Plots
    ) -> some View {
        VStack(spacing: header.gap) {
            HStack(spacing: gap) { meters() }
            HStack(spacing: gap) { plots() }
        }.padding(.horizontal, margin).padding(.top, 11).padding(.bottom, 8).frame(width: column)
    }

    private var missing: some View {
        Text("Not measured").font(.system(size: 11)).foregroundStyle(secondaryInk)
    }

    private func gauge(_ name: String, value: String?, share: Double?, scale: LoadScale,
                       subtitle: String? = nil, short: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 4) {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 4) {
                        Text(name)
                        if let subtitle {
                            Text(subtitle).font(.system(size: 11, weight: .medium)).foregroundStyle(secondaryInk)
                        }
                    }.fixedSize()
                    Text(short ?? name).accessibilityLabel(name)
                }.frame(maxWidth: .infinity, alignment: .leading)
                Text(value ?? "—").monospacedDigit().fixedSize()
            }.font(titleFont).frame(height: header.titleHeight)
            Group {
                if let share {
                    Canvas { context, size in
                        let step = size.width / 20, fill = size.width * min(1, max(0, share))
                        let segments = (0..<20).map {
                            CGRect(x: CGFloat($0) * step, y: 0, width: step - 1.5, height: size.height)
                        }
                        context.fill(segments, secondaryInk.opacity(0.18))
                        context.clip(to: Path(CGRect(x: 0, y: 0, width: fill, height: size.height)))
                        context.fill(segments, scale.color(share))
                    }.frame(height: trackHeight).clipShape(RoundedRectangle(cornerRadius: 2))
                } else { missing }
            }.frame(height: header.meterHeight)
        }.frame(width: half, alignment: .leading).contentShape(Rectangle())
    }

    private var pressure: some View {
        VStack(alignment: .leading, spacing: 0) {
            ViewThatFits(in: .horizontal) {
                Text("Memory Pressure").fixedSize()
                Text("Pressure").accessibilityLabel("Memory Pressure")
            }.font(half < 110 ? .system(size: 11, weight: .semibold) : titleFont)
                .frame(height: header.titleHeight)
            HStack(spacing: 7) {
                if let level = sample?.pressure {
                    HStack(spacing: 2) {
                        ForEach(1...3, id: \.self) { i in
                            RoundedRectangle(cornerRadius: 2).fill(i <= level.segments ? level.ink : secondaryInk.opacity(0.18))
                        }
                    }.frame(height: trackHeight)
                    Text(level.title).font(.system(size: rowSize, weight: .semibold)).fixedSize()
                } else { missing }
            }.frame(height: header.meterHeight)
        }.frame(width: half, alignment: .leading).contentShape(Rectangle()).tip(tip) {
            .init("Memory Pressure", [("Pressure", sample?.pressure.title ?? "Not measured"),
                                      ("Memory in use", sample.map { gigabytes($0.memory) } ?? "—"),
                                      ("Swap", sample.map { gigabytes($0.swap) } ?? "—")])
        }
    }

    private var cpuTip: HoverTip.Content {
        guard let minute else { return .init("CPU", [("Busy", "Not measured")]) }
        let apps = hour.busyApps.map { ($0, minute.agents[$0] ?? 0) }
        let rest = max(0, minute.cpu - apps.reduce(0) { $0 + $1.1 })
        var rows = [("Processor", percent(minute.cpu))]
        rows += apps.map { (agentName($0), percent($1)) }
        rows.append(("Everything else", percent(rest)))
        if let sample { rows.append(("Load average", sample.load.formatted(.number.precision(.fractionLength(1))))) }
        return .init("CPU", rows)
    }

    private var memoryTip: HoverTip.Content {
        guard let sample else { return .init("Memory", [("Used", "Not measured")]) }
        let held = sample.agents.mapValues(\.memory)
        let apps = inAgentOrder(held.filter { $0.value >= capacity / 200 }.keys)
        let rest = max(0, sample.memory - apps.reduce(0) { $0 + (held[$1] ?? 0) })
        var rows = [("Used", gigabytes(sample.memory) + " of " + gigabytes(capacity))]
        rows += apps.map { (agentName($0), gigabytes(held[$0] ?? 0)) }
        rows += [("Everything else", gigabytes(rest)), ("Free", gigabytes(max(0, capacity - sample.memory))),
                 ("Swap", gigabytes(sample.swap)), ("Pressure", sample.pressure.title)]
        return .init("Memory", rows)
    }

    private func chart(_ bars: HourBars) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: width < 250 ? 6 : 10) {
                Text(bars.kind.rawValue).font(titleFont).fixedSize()
                if bars.kind == .power { allocations }
                Spacer(minLength: 0)
                if bars.kind == .power, let fan = sample?.fan {
                    Text(fanText(fan, short: width < 250)).font(.system(size: rowSize, weight: .medium))
                        .monospacedDigit().foregroundStyle(secondaryInk).fixedSize()
                }
            }.frame(height: header.titleHeight).contentShape(Rectangle()).tip(tip) { summary(bars) }
            direction(bars, down: false).tip(tip) { summary(bars) }
            GeometryReader { geo in
                let layout = HourBars.Layout(size: geo.size)
                let selected = cursor.point
                Canvas { context, _ in bars.draw(layout, hour: hour, selected: selected, in: context) }
                    .contentShape(Rectangle())
                    .hourTip(tip, cursor, pointAt: layout.point, origin: geo.frame(in: .named(HoverTip.space)).origin) { i in
                        .init(clockTime(hour.time(i), seconds: false), rows(bars, hour.minutes[i]))
                    }
            }.accessibilityElement(children: .ignore)
                .accessibilityLabel(bars.upper.label + " above and " + bars.lower.label + " below, last hour")
                .accessibilityValue(bars.rows(minute).map { $0.0 + " " + $0.1 }.joined(separator: ", "))
            direction(bars, down: true).tip(tip) { summary(bars) }
        }
    }

    private func direction(_ bars: HourBars, down: Bool) -> some View {
        let band = down ? bars.lower : bars.upper
        let label = bars.kind == .network && width < 250 ? (down ? "Down" : "Up") : band.label
        return HStack(spacing: 3) {
            Text(down ? "↓" : "↑").font(.system(size: 13, weight: .bold)).foregroundStyle(band.ink(minute.flatMap(band.value)))
            Text(label).foregroundStyle(secondaryInk)
            Spacer(minLength: 0)
            Text(band.amount(minute) ?? "—").fontWeight(.medium).monospacedDigit().fixedSize()
        }.overlay {
            if bars.kind == .power, let high = band.high {
                Text("Peak \(Int(high.rounded())) \(down ? "°C" : "W")")
                    .foregroundStyle(secondaryInk).monospacedDigit().frame(width: 6 * rowSize, alignment: .leading)
            }
        }.font(.system(size: rowSize)).frame(height: header.directionHeight).contentShape(Rectangle())
    }

    @ViewBuilder private var allocations: some View {
        if let setup {
            link(setup)
        } else {
            Shares(apps: poweredApps) { app in
                guard let minute, let amount = part(minute, app) else { return nil }
                return "\(Int(amount.rounded())) W"
            }
        }
    }

    private func fanText(_ fan: Double, short: Bool = false) -> String {
        guard fan > 0 else { return "Fan off" }
        return (short ? "" : "Fan ") + number(Int(fan.rounded())) + " rpm"
    }

    private func summary(_ bars: HourBars) -> HoverTip.Content {
        var values = rows(bars, hour.now)
        if bars.kind != .power {
            values += [bars.upper, bars.lower].map { ($0.label + " peak", $0.high.map($0.format) ?? "Not measured") }
        }
        return .init(bars.kind.rawValue, values)
    }

    private func rows(_ bars: HourBars, _ minute: MacHour.Minute?) -> [(String, String)] {
        var values = bars.rows(minute)
        guard bars.kind == .power, let minute else { return values }
        values.append(("Sensor", "CPU"))
        if let fan = minute.snapshot?.fan { values.append(("Fan", fanText(fan))) }
        guard let chip = minute.chip else { return values }
        if let total = minute.watts, chip.agents != nil {
            let apps = poweredApps.map { ($0, part(minute, $0) ?? 0) }
            values += apps.map { (agentName($0), watts($1)) }
            values.append(("Everything else", watts(max(0, total - apps.reduce(0) { $0 + $1.1 }))))
        }
        return values + [("CPU", watts(chip.cpu)), ("GPU", watts(chip.gpu)), ("Neural Engine", watts(chip.neural))]
    }

    // The two sensors are read a moment apart, so the parts are kept within the total.
    private func part(_ minute: MacHour.Minute, _ app: String) -> Double? {
        guard let agents = minute.chip?.agents, let total = minute.watts else { return nil }
        let sum = agents.values.reduce(0, +)
        return (agents[app] ?? 0) * (sum > total ? total / sum : 1)
    }

    private static let help = "Open Settings to see how many watts each agent draws"

    private func link(_ setup: PowerSetup) -> some View {
        Button(action: openSettings) {
            HStack(spacing: 4) {
                ViewThatFits(in: .horizontal) {
                    Text(setup.rawValue + " per agent").fixedSize()
                    Text(setup.rawValue).fixedSize()
                }
                Image(systemName: "arrow.up.right").font(.system(size: 11, weight: .semibold))
            }.font(.system(size: 12, weight: .medium)).foregroundStyle(secondaryInk)
                .padding(.horizontal, 6).frame(height: header.titleHeight).modifier(ToolFill()).contentShape(Rectangle())
        }.buttonStyle(.plain).padding(.horizontal, -6).help(Self.help).accessibilityLabel(setup.title)
    }
}

private extension MacReading.Pressure {
    var title: String {
        switch self { case .normal: "Normal"; case .warning: "High"; case .critical: "Critical" }
    }
    var segments: Int {
        switch self { case .normal: 1; case .warning: 2; case .critical: 3 }
    }
    var ink: Color {
        switch self { case .normal: LoadScale.cyan; case .warning: gold; case .critical: danger }
    }
}

private struct Shares: View {
    let apps: [String]
    let amount: (String) -> String?

    var body: some View {
        ViewThatFits(in: .horizontal) {
            ForEach(Array(stride(from: apps.count, through: 0, by: -1)), id: \.self) { count in
                HStack(spacing: 9) {
                    ForEach(apps.prefix(count), id: \.self) { app in
                        HStack(spacing: 4) {
                            SessionIcon(app: app, size: 14)
                            Text(amount(app) ?? "—").font(.system(size: 12, weight: .semibold)).monospacedDigit()
                        }.fixedSize().accessibilityElement(children: .ignore)
                            .accessibilityLabel("\(agentName(app)) \(amount(app) ?? "unknown")")
                    }
                }
            }
        }
    }
}
