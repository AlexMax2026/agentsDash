import SwiftUI

// One line of an open session: one kind of its time, or one subagent.
struct LaneLine: Identifiable {
    let id, name: String
    // Nil for a subagent, which shows all of its own.
    var wait: LiveReport.Wait?
    // Over the time shown.
    let time: Int
    var share: Int?
    // Set for what goes on now.
    let state: LaneState?
    let tips: [LiveReport.Tip]
    let cells: [LiveReport.Cell]
    let failures: [Int]
    let estimated: Bool
    var length: String { wait?.length(time, estimated: estimated) ?? duration(time) }

    // None until the report has this row open.
    static func all(_ lane: LiveReport.Lane) -> [Self] {
        guard let timeline = lane.timeline, let detail = timeline.detail else { return [] }
        let shares = percentages(detail.kinds.map { Double($0.time) })
        let kinds = zip(LiveReport.Wait.known, zip(detail.kinds, shares)).map { wait, line in
            Self(
                id: wait.title, name: wait.title, wait: wait, time: line.0.time, share: line.1, state: line.0.state,
                tips: line.0.tips, cells: timeline.cells, failures: timeline.failures, estimated: timeline.estimated)
        }
        return kinds + detail.agents.map { agent in
            Self(
                id: "agent/" + agent.id, name: agent.name.isEmpty ? "Subagent" : agent.name, time: agent.time,
                state: agent.state, tips: agent.tips, cells: agent.cells, failures: agent.failures,
                estimated: timeline.estimated)
        }
    }
}

struct LaneDetail: View {
    private static let height: CGFloat = 22
    let lane: LiveReport.Lane
    let axis: TimeAxis
    let layout: BoardLayout
    let lit: TrackKey?
    let pointer: BoardPointer
    let openRequests: () -> Void

    var body: some View {
        let hidden = lane.timeline?.detail?.hidden ?? 0
        HStack(alignment: .top, spacing: layout.gap) {
            VStack(alignment: .leading, spacing: 0) {
                if lane.remote && lane.timeline == nil {
                    Note(text: "Open Sessions to see recorded calls.")
                        .frame(width: layout.name + layout.gap + axis.width, alignment: .leading)
                }
                ForEach(LaneLine.all(lane)) { line in
                    HStack(spacing: layout.gap) {
                        label(line).frame(width: layout.name, alignment: .leading)
                        LaneTrack(axis: axis, lit: lit) {
                            LaneMarks(
                                line.cells, failures: line.failures, only: line.wait, line.state, on: $0, height: $1)
                        }
                            .overlay { TrackHover(target: .line(lane.id, line.id), pointer: pointer) }
                    }.frame(height: Self.height)
                }
                if hidden > 0 {
                    Text(countLabel(hidden, "more subagent")).hintLabel().padding(.leading, 34).frame(height: Self.height)
                }
            }
            turnSummary.frame(width: layout.side, alignment: .leading)
        }
        .padding(.horizontal, BoardLayout.margin).padding(.top, 2).padding(.bottom, 6)
        .background(secondaryInk.opacity(0.05)).overlay(alignment: .bottom) { Hairline() }
    }

    private func label(_ line: LaneLine) -> some View {
        HStack(spacing: 6) {
            if let wait = line.wait {
                TrackSwatch(key: .wait(wait))
            } else {
                Image(systemName: "arrow.triangle.branch").font(.system(size: 11)).foregroundStyle(secondaryInk)
                    .frame(width: TrackSwatch.width)
            }
            Text(line.name).lineLimit(1)
            Spacer(minLength: 4)
            Text(line.length + (line.share.map { " · \($0)%" } ?? "")).font(.system(size: 11.5))
                .foregroundStyle(secondaryInk).monospacedDigit().fixedSize()
        }.font(.system(size: 12)).padding(.leading, 32)
            .help(line.wait?.note ?? line.name + ". " + (line.state.map { $0.heading + ", " + $0.summary } ?? "Finished"))
    }

    private var turnSummary: some View {
        let turn = lane.turns.last
        let prompt = turn.flatMap { lane.lastPrompt(in: $0) }
        let input = prompt.map { $0.text.isEmpty ? clockTime($0.time) : $0.text } ?? "—"
        return VStack(alignment: .leading, spacing: 0) {
            if let origin = lane.origin, lane.wordsHidden == true || lane.outdated {
                Note(text: "The words are on \(origin.name).")
            } else {
                field("User") {
                    Text(input).lineLimit(1).help(input)
                }
                field(lane.state.summaryLabel) {
                    Text(lane.state.summary).font(.system(size: 12.5, weight: .medium))
                        .lineLimit(2).help(lane.state.summary)
                }
            }
            if let turn {
                field("Turn") { usage(turn) }
            }
            HStack(spacing: 7) {
                if let turn { counts(turn) }
                Spacer(minLength: 0)
                Button(action: openRequests) {
                    HStack(spacing: 4) {
                        Text(Page.request.title)
                        Image(systemName: "arrow.up.right").font(.system(size: 11))
                    }.fontWeight(.semibold).foregroundStyle(aqua)
                        .frame(height: Self.height).contentShape(Rectangle())
                }.buttonStyle(.plain).fixedSize().accessibilityLabel("Open in " + Page.request.title)
            }.padding(.leading, 48)
        }.font(.system(size: 12)).fixedSize(horizontal: false, vertical: true)
    }

    private func field(_ name: String, @ViewBuilder value: () -> some View) -> some View {
        HStack(spacing: 8) {
            Text(name).font(.system(size: 11.5)).foregroundStyle(secondaryInk)
                .frame(width: 40, alignment: .leading)
            value()
        }.frame(minHeight: Self.height).accessibilityElement(children: .combine)
    }

    private func usage(_ turn: LiveReport.Turn) -> some View {
        let end = turn.end ?? axis.clock.seen
        let until = turn.end == nil && !axis.clock.stale ? "now" : clockTime(end)
        return HStack(spacing: 7) {
            Text(duration(max(0, end - turn.start))).fontWeight(.semibold).fixedSize()
            SplitBar(split: turn.split, height: 7).padding(.horizontal, 3)
            Text(compact(turn.tokens, digits: 3) + " tokens").fixedSize()
            if let cost = turn.cost {
                Text(cost).foregroundStyle(secondaryInk).fixedSize()
            }
        }.monospacedDigit().help(clockTime(turn.start) + " – " + until + "\n" + (turn.unpriced > 0
            ? "Subagents included. \(countLabel(turn.unpriced, "model call")) without a list price."
            : "Subagents included. Dollars are estimated from list prices."))
    }

    private func counts(_ turn: LiveReport.Turn) -> some View {
        // As Sessions counts them, which the button beside it opens. In full, one line would not hold both.
        let calls = number(turn.responses) + " model · " + countLabel(turn.tools, "tool call")
        let failed = Text(number(turn.failed) + " failed").foregroundStyle(danger).fontWeight(.semibold)
        return Group {
            if turn.failed > 0 { Text("\(calls) · \(failed)") } else { Text(calls) }
        }.font(.system(size: 11.5)).monospacedDigit().foregroundStyle(secondaryInk)
            .fixedSize(horizontal: false, vertical: true)
    }
}

struct SplitBar: View {
    let split: [Int]
    var height: CGFloat = 8

    var body: some View {
        let parts = zip(LiveReport.Wait.known, split).filter { $0.1 > 0 }
        let sum = max(1, parts.reduce(0) { $0 + $1.1 })
        GeometryReader { geo in
            let room = geo.size.width - 1.5 * CGFloat(max(0, parts.count - 1))
            HStack(spacing: 1.5) {
                ForEach(parts, id: \.0) { wait, time in
                    wait.color.frame(width: max(1, room * CGFloat(time) / CGFloat(sum)))
                }
            }.frame(maxWidth: .infinity, alignment: .leading).clipShape(RoundedRectangle(cornerRadius: 2))
        }.frame(height: height).padding(.vertical, 2).accessibilityHidden(true)
    }
}
