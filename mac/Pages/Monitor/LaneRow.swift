import SwiftUI

struct LaneRow: View {
    let lane: LiveReport.Lane
    let axis: TimeAxis
    let layout: BoardLayout
    let usage: LiveUsage
    let sort: MonitorOrder.Field
    let open, focused: Bool
    let lit: TrackKey?
    let pointer: BoardPointer
    let toggle, done: () -> Void
    @State private var over = false

    private var state: LaneState { lane.state }
    private var stale: Bool { axis.clock.stale || lane.outdated }
    private var asOf: String? { lane.lastReport(at: axis.clock.now) }
    private var quiet: Bool { state.group == .quiet }
    // Nothing more happens on its own, so the user can mark it done.
    private var stopped: Bool { state.group == .yours || [.error, .stalled, .limit].contains(state.phase) }
    private var tint: Color { stale || quiet ? secondaryInk : state.tint }

    var body: some View {
        HStack(spacing: layout.gap) {
            title.frame(width: layout.name, alignment: .leading)
            LaneTrack(axis: axis, lit: lit) { LaneMarks(lane, on: $0, height: $1) }
                .overlay { TrackHover(target: .lane(lane.id), pointer: pointer) }
            now.frame(width: layout.now, alignment: .leading)
            context.frame(width: layout.context, alignment: .trailing)
            used.frame(width: layout.used, alignment: .trailing)
        }
        .padding(.horizontal, BoardLayout.margin).frame(height: layout.lane)
        .background(over ? secondaryInk.opacity(0.07) : open ? secondaryInk.opacity(0.05) : .clear)
        .background(state.group == .needs && !stale ? tint.opacity(0.06) : .clear)
        .overlay(alignment: .leading) {
            if state.group == .needs { Rectangle().fill(tint).frame(width: 3) }
        }
        .overlay(alignment: .bottom) { if !open { Hairline() } }
        .overlay { if focused { RoundedRectangle(cornerRadius: 5).strokeBorder(aqua, lineWidth: 1.5) } }
        .contentShape(Rectangle())
        .onHover { over = $0 }
        .onTapGesture(perform: toggle)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(lane.name), \(agentName(lane.app)). \(spoken)")
        .accessibilityAddTraits(.isButton).accessibilityValue(open ? "Expanded" : "Folded")
        .accessibilityAction(.default, toggle)
    }

    private var elapsed: Int { (stale ? axis.clock.seen : axis.clock.now) - state.since }
    private var spoken: String {
        asOf ?? (quiet ? finished : state.heading + ", " + duration(elapsed) + ". " + lane.explanation)
    }
    private var finished: String { (state.phase == .done ? "Finished " : state.label + " · ") + ago(axis.clock.now - state.since) }

    private var title: some View {
        let place = sort.place(lane, now: axis.clock.now)
        return VStack(alignment: .leading, spacing: 2) {
            Text(lane.name).font(.system(size: 12.5, weight: .semibold))
            HStack(spacing: 5) {
                SessionIcon(app: lane.app, size: 14)
                Text(place).hintLabel().help(place)
                if lane.running > 0 {
                    Spacer(minLength: 0)
                    HStack(spacing: 3) {
                        Image(systemName: "arrow.triangle.branch").font(.system(size: 11))
                        Text(String(lane.running)).fontWeight(.semibold)
                    }.hintLabel().fixedSize().help(countLabel(lane.running, "subagent"))
                }
            }
        }.lineLimit(1).help("\(lane.name)\n\(agentName(lane.app)) · \(lane.model.known)\nSession ID: \(lane.thread)")
    }

    @ViewBuilder private var now: some View {
        if let asOf {
            Text(asOf).font(.system(size: 12)).foregroundStyle(gold).lineLimit(2)
        } else if quiet {
            Text(finished).hintLabel().lineLimit(1).help(state.statusHint(app: lane.app))
        } else {
            let calm = state.group == .working && !state.slow && state.retry == nil
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    if calm && !stale, let wait = state.wait {
                        TrackSwatch(key: .wait(wait)).frame(width: 15)
                    } else {
                        Image(systemName: state.icon).font(.system(size: 12, weight: .medium)).foregroundStyle(tint)
                            .frame(width: 15)
                    }
                    Text(state.heading).lineLimit(1).foregroundStyle(stale ? secondaryInk : calm ? primaryInk : tint)
                    Spacer(minLength: 0)
                    // Steps under five seconds pass too fast to time.
                    if !stale && state.phase != .limit && (state.group != .working || elapsed >= 5_000) {
                        Text(timer(elapsed)).monospacedDigit().fixedSize().foregroundStyle(calm ? primaryInk : tint)
                    }
                }.font(.system(size: 13, weight: .semibold)).help(state.statusHint(app: lane.app))
                HStack(spacing: 10) {
                    Text(lane.subtitle(open: open, clock: axis.clock)).hintLabel().lineLimit(1).help(lane.updateHint ?? lane.explanation)
                    if !stale && stopped {
                        Spacer(minLength: 0)
                        doneButton
                    } else if !stale, state.group == .working, let usual = state.usual,
                        let share = state.meter(elapsed) {
                        Spacer(minLength: 0)
                        Meter(share: elapsed >= 5_000 ? share : 0, color: state.slow ? gold : secondaryInk, notch: LaneState.notch)
                            .frame(width: 46).help("95% finish within \(duration(usual.p95)). The notch marks that time.")
                    }
                }
            }
        }
    }

    @ViewBuilder private var context: some View {
        if lane.context > 0 {
            let share = lane.compaction.map { Double(lane.context) / Double(max(1, $0)) }
            let full = share ?? 0 >= 0.85 && !quiet && !stale
            VStack(alignment: .trailing, spacing: 6) {
                Text(compact(lane.context, digits: 3)).monospacedDigit()
                    .foregroundStyle(full ? gold : quiet || stale ? secondaryInk : primaryInk)
                if let share { Meter(share: share, color: full ? gold : secondaryInk) }
            }.font(.system(size: 12.5, weight: .medium)).help(
                lane.compaction.map {
                    "\(number(lane.context)) tokens. Sessions with this model were compacted near \(compact($0, digits: 3))."
                } ?? "\(number(lane.context)) tokens. No compaction of this model on record.")
        } else {
            Text("—").hintLabel().help("\(agentName(lane.app)) does not log the context size")
        }
    }

    // Taller than its line, without making the row taller than the others.
    private var doneButton: some View {
        Button(action: done) {
            Text("Done").font(.system(size: 11, weight: .semibold)).padding(.horizontal, 8).frame(height: 18)
                .background(secondaryInk.opacity(0.13), in: Capsule()).contentShape(Capsule())
        }.buttonStyle(.plain).fixedSize().padding(.vertical, -2).help("Move to Quiet until its next step")
    }

    @ViewBuilder private var used: some View {
        let total = usage.total(of: lane)
        if total > 0 {
            VStack(alignment: .trailing, spacing: 6) {
                Text(usage.text(total)).monospacedDigit().foregroundStyle(quiet || stale ? secondaryInk : primaryInk)
                Meter(share: total / max(total, usage.largest))
            }.font(.system(size: 12.5, weight: .medium))
                .help(usedHelp + " The bar compares it with the largest session listed.")
        } else if let timeline = lane.timeline {
            Text(usage.priced && timeline.tokens > 0 ? "Unpriced" : "0").hintLabel().help(usedHelp)
        } else {
            Text("—").hintLabel()
        }
    }

    private var usedHelp: String {
        guard let timeline = lane.timeline else { return "" }
        let text = "\(number(timeline.tokens)) tokens since it started \(ago(axis.clock.now - lane.first)), subagents included."
        guard usage.priced && timeline.unpriced > 0 else { return text }
        return text + " Without a list price: \(countLabel(timeline.unpriced, "model call"))."
    }
}
