import SwiftUI

// What the pointer is over. Only the cursor observes it, so moving it never redraws the rows.
@MainActor
final class BoardPointer: ObservableObject {
    static let space = "monitor"
    enum Target: Equatable {
        case lane(String), charts
        // One line of an open session.
        case line(String, String)
    }
    struct Spot: Equatable {
        let target: Target
        let point: CGPoint
        let row: CGRect
    }
    @Published var spot: Spot?
    private var held: LaneBoard.Order?
    private var heldRanking: [String]?
    private var moved = Date.distantPast

    func leave(_ target: Target) { if spot?.target == target { spot = nil } }

    // Rows stay in place while the pointer moves over them. A pointer at rest must not hide that a
    // session needs the user, so the hold ends after five seconds.
    var order: LaneBoard.Order? { Date().timeIntervalSince(moved) < 5 ? held : nil }
    var ranking: [String]? { order == nil ? nil : heldRanking }
    func hold(_ order: LaneBoard.Order, ranking: [String]? = nil) {
        if self.order == nil { held = order; heldRanking = ranking }
        moved = Date()
    }
    func release() { held = nil; heldRanking = nil }
}

struct TrackHover: View {
    let target: BoardPointer.Target
    let pointer: BoardPointer

    var body: some View {
        GeometryReader { geo in
            Color.clear.contentShape(Rectangle())
                .onContinuousHover(coordinateSpace: .named(BoardPointer.space)) { phase in
                    switch phase {
                    case .active(let point):
                        let row = geo.frame(in: .named(BoardPointer.space))
                        pointer.spot = .init(target: target, point: point, row: row)
                    case .ended: pointer.leave(target)
                    }
                }
        }
    }
}

struct BoardCursor: View {
    @ObservedObject var pointer: BoardPointer
    let report: LiveReport
    let time: LiveTime
    let usage: LiveUsage
    let axis: TimeAxis
    let layout: BoardLayout
    // Where the rows begin.
    let top: CGFloat
    @State private var box = CGSize.zero

    var body: some View {
        GeometryReader { geo in
            Rectangle().fill(axis.clock.stale ? secondaryInk : aqua).frame(width: 1.5)
                .padding(.top, top - 2).offset(x: layout.left + axis.width)
            if let spot = pointer.spot {
                let x = min(axis.width, max(0, spot.point.x - layout.left))
                let moment = axis.time(at: x)
                let reading = reading(spot.target, at: moment)
                if let span = reading.span {
                    let left = axis.x(span.lowerBound)
                    RoundedRectangle(cornerRadius: 3).fill(primaryInk.opacity(0.1))
                        .frame(width: max(3, axis.x(span.upperBound) - left), height: spot.row.height)
                        .offset(x: layout.left + left, y: spot.row.minY)
                }
                Rectangle().fill(secondaryInk).frame(width: 1).padding(.top, top - 2).offset(x: layout.left + x)
                Text(clockTime(moment, seconds: axis.minutes <= 60)).font(.system(size: 11.5, weight: .semibold))
                    .monospacedDigit().padding(.horizontal, 7).padding(.vertical, 2)
                    .modifier(FloatingGlass()).fixedSize()
                    .position(x: layout.left + x, y: top - 13)
                // It sits next to the row and never covers it.
                let above = spot.row.minY - box.height - 6
                TrackTip(reading: reading).onGeometryChange(for: CGSize.self) { $0.size } action: { box = $0 }
                    .offset(
                        x: spot.point.x + 14 + box.width > geo.size.width - 8
                            ? spot.point.x - box.width - 14 : spot.point.x + 14,
                        y: above >= 8 ? above : min(spot.row.maxY + 6, geo.size.height - box.height - 8))
            }
        }.allowsHitTesting(false).accessibilityHidden(true)
    }

    private func reading(_ target: BoardPointer.Target, at moment: Int) -> TrackReading {
        if moment > axis.clock.seen && axis.clock.stale {
            return TrackReading(title: "No data", lines: ["The collector was not running"])
        }
        func lane(_ id: String) -> LiveReport.Lane? { report.lanes.first { $0.id == id } }
        switch target {
        case .charts: return .charts(time, usage, at: moment, on: axis)
        case .lane(let id):
            guard let lane = lane(id) else { return .nothing }
            return unknown(lane, at: moment) ?? .lane(lane, at: moment, on: axis.known(for: lane))
        case .line(let id, let line):
            guard let lane = lane(id), let line = LaneLine.all(lane).first(where: { $0.id == line }) else { return .nothing }
            return unknown(lane, at: moment) ?? .line(line, at: moment, on: axis.known(for: lane))
        }
    }

    private func unknown(_ lane: LiveReport.Lane, at moment: Int) -> TrackReading? {
        guard let last = lane.lastReport(at: axis.clock.now), moment > axis.known(for: lane).clock.seen else { return nil }
        return TrackReading(title: "No data", lines: [last])
    }
}

struct TrackTip: View {
    let reading: TrackReading

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                if let wait = reading.wait { TrackSwatch(key: .wait(wait)) }
                Text(reading.title).font(.system(size: 13, weight: .semibold))
            }.padding(.bottom, 2)
            if !reading.time.isEmpty { Text(reading.time).foregroundStyle(floatingLabel) }
            if !reading.parts.isEmpty {
                table(reading.parts) { TrackSwatch(key: .wait($0.wait)) } name: { $0.wait.title } value: { $0.text }
            }
            // Consecutive steps can report the same message.
            ForEach(reading.lines.indices, id: \.self) { Text(reading.lines[$0]).foregroundStyle(floatingLabel) }
            ForEach(reading.failures.indices, id: \.self) { index in
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: "xmark").font(.system(size: 9, weight: .bold)).foregroundStyle(danger)
                    Text(reading.failures[index])
                }
            }
            if let usage = reading.usage {
                Divider().padding(.vertical, 4)
                Text(usage.title).font(.system(size: 13, weight: .semibold)).padding(.bottom, 2)
                table(usage.models) {
                    Circle().fill($0.tone.color).frame(width: 8, height: 8)
                } name: { ModelFamily.shortName($0.name).known } value: { $0.text }
            }
            if let turn = reading.turn {
                Divider().padding(.vertical, 4)
                Text(turn.prompt)
                ForEach(turn.totals, id: \.self) { Text($0).foregroundStyle(floatingLabel) }
                let whole = percentages(turn.split.map(Double.init))
                if whole.contains(where: { $0 > 0 }) {
                    SplitBar(split: turn.split)
                    let parts = zip(LiveReport.Wait.known, whole).filter { $0.1 >= 3 }
                    Text(parts.map { "\($0.title) \($1)%" }.joined(separator: " · ")).foregroundStyle(floatingLabel)
                }
            }
        }.lineLimit(2)
        .modifier(HoverTipStyle(maxWidth: 350))
    }

    private func table<Row: Identifiable>(
        _ rows: [Row], @ViewBuilder mark: @escaping (Row) -> some View, name: @escaping (Row) -> String,
        value: @escaping (Row) -> String
    ) -> some View {
        Grid(alignment: .leading, horizontalSpacing: 6, verticalSpacing: 3) {
            ForEach(rows) { row in
                GridRow {
                    mark(row).frame(width: TrackSwatch.width)
                    Text(name(row)).foregroundStyle(floatingLabel).frame(minWidth: 96, alignment: .leading)
                    Text(value(row)).fontWeight(.semibold).gridColumnAlignment(.trailing)
                }
            }
        }
    }
}
