import SwiftUI

struct TimeAxis: Equatable {
    let clock: LiveClock
    let minutes: Int
    let width: CGFloat
    // Pixels in a point.
    var scale: CGFloat = 2

    private var span: Int { minutes * 60_000 }
    var start: Int { clock.now - span }
    // Every moment keeps its own pixel, so bars leave no seams and keep their width while they move.
    func x(_ time: Int) -> CGFloat {
        let pixel = Double(span) / Double(max(1, width * scale))
        let pixels = (Double(time) / pixel).rounded() - (Double(start) / pixel).rounded()
        return min(width, max(0, CGFloat(pixels) / scale))
    }
    func time(at x: CGFloat) -> Int { start + Int(x / max(1, width) * CGFloat(span)) }

    // Nothing is known of a session after the last report of its computer.
    func known(for lane: LiveReport.Lane) -> Self {
        guard lane.outdated, let asOf = lane.asOf else { return self }
        return Self(clock: LiveClock(now: clock.now, seen: min(clock.seen, asOf)), minutes: minutes, width: width, scale: scale)
    }

    var ticks: [(label: String, x: CGFloat)] {
        [4, 3, 2, 1].map { quarter in
            let seconds = minutes < 4 ? minutes * 15 * quarter : (minutes * quarter + 2) / 4 * 60
            let amount = seconds % 60 == 0 ? LiveSelection.label(seconds / 60) : "\(seconds)s"
            return (amount + (quarter == 4 ? " ago" : ""), x(clock.now - seconds * 1000))
        }
    }
}

// Where a line of the timeline draws what. The canvas only fills these shapes. The server works above
// the middle line and this Mac below it, so the place says where and the color says what.
struct LaneMarks {
    struct Bar: Equatable {
        let rect: CGRect
        let wait: LiveReport.Wait
    }

    private static let line: CGFloat = 0.8
    // A line for one kind of work has no other side, so its bars stand at the bottom.
    let alone: Bool
    let middle, full: CGFloat
    private let gap: CGFloat
    var bars = [Bar]()
    // Answers in progress. What the model does shows once they are complete.
    var open = [CGRect]()
    // Since when it is your turn, with a dot where the last turn ended if that is on the axis.
    var rest: (line: CGRect, stop: CGRect?, failed: Bool)?
    var late = [(rect: CGRect, stalled: Bool)]()
    var held: CGRect?
    var failures = [CGRect]()
    var prompts = [CGFloat]()

    init(
        _ cells: [LiveReport.Cell], failures: [Int], only: LiveReport.Wait? = nil, _ state: LaneState?,
        on axis: TimeAxis, height: CGFloat
    ) {
        let small = height < 30
        alone = only != nil
        middle = alone ? height - 5 : small ? height / 2 : 23
        full = alone ? 13 : small ? 8 : 14
        gap = alone || small ? 0 : 0.6
        for cell in cells where cell.end ?? .max > axis.start { add(cell, only: only, on: axis) }
        let seen = axis.clock.seen
        if only == nil || only == .run {
            let tall: CGFloat = alone ? 3 : small ? 2 : 4
            let y = min(alone ? middle + 1 : middle + full + 2, height - tall)
            self.failures = failures.filter { $0 >= axis.start && $0 <= seen }
                .map { CGRect(x: axis.x($0) - 1, y: y, width: 2, height: tall) }
        }
        guard let state else { return }
        if state.waitsForAnswer {
            let left = axis.x(state.since)
            held = CGRect(
                x: left, y: middle - full, width: max(2, axis.x(seen) - left), height: alone ? full : 2 * full)
        } else if state.runs, let limits = state.late {
            // An open step turns gold when it is slow and red when it is stalled, on the side it waits for.
            let slow = state.since + limits.slow, stalled = state.since + limits.stalled
            late = [(slow, stalled, false), (stalled, Int.max, true)].compactMap { from, to, stalled in
                guard seen > from, to > axis.start else { return nil }
                let left = axis.x(from), right = max(left + 1, axis.x(min(to, seen)))
                return (box(state.tool.isEmpty ? .answer : .run, from: left, to: right, height: full), stalled)
            }
        }
    }

    init(_ lane: LiveReport.Lane, on axis: TimeAxis, height: CGFloat) {
        let timeline = lane.timeline
        self.init(timeline?.cells ?? [], failures: timeline?.failures ?? [], lane.state, on: axis, height: height)
        if let start = timeline?.rest, lane.state.group == .yours || lane.state.phase == .error {
            let left = axis.x(start), radius: CGFloat = 2.8
            let stop = CGRect(
                x: min(left, axis.width - 2 * radius), y: middle + 0.4 - radius, width: 2 * radius, height: 2 * radius)
            rest = (
                CGRect(x: left, y: middle - 0.4, width: max(1, axis.x(axis.clock.seen) - left), height: 1.6),
                left > 0 ? stop : nil, lane.state.phase == .error)
        }
        prompts = lane.prompts.map(\.time).filter { $0 > axis.start && $0 <= axis.clock.seen }.map(axis.x)
    }

    private func box(
        _ wait: LiveReport.Wait, from left: CGFloat, to right: CGFloat, height: CGFloat, above: CGFloat = 0
    ) -> CGRect {
        let y = wait == .run && !alone ? middle + Self.line + gap : middle - gap - above - height
        return CGRect(x: left, y: y, width: right - left, height: height)
    }

    private mutating func add(_ cell: LiveReport.Cell, only: LiveReport.Wait?, on axis: TimeAxis) {
        let left = axis.x(cell.start), right = max(left + 1, axis.x(cell.end ?? axis.clock.seen))
        if cell.share[.answer] > 0.98 {
            guard only == nil || only == .think else { return }
            // Columns in which every thread waits for the model join into one outline.
            let last = open.last.flatMap { left - $0.maxX < 1 ? $0 : nil }
            if last != nil { open.removeLast() }
            let start = last?.minX ?? left
            open.append(CGRect(x: start, y: middle - full, width: right - start, height: full))
            return
        }
        if let only {
            let height = (cell.share[only] + (only == .think ? cell.share[.answer] : 0)) * full
            if height > 0.3 { bars.append(Bar(rect: box(only, from: left, to: right, height: max(1, height)), wait: only)) }
            return
        }
        var above: CGFloat = 0
        for wait in [LiveReport.Wait.think, .write, .edit, .answer, .run] {
            let height = cell.share[wait] * full
            // An answer in progress next to other work only fits as a plain bar.
            guard height >= (wait == .answer ? 1 : 0.2) else { continue }
            bars.append(Bar(rect: box(wait, from: left, to: right, height: height, above: above), wait: wait))
            above += height
        }
    }
}

extension LaneState {
    // A step whose duration means something. Waiting for subagents has no usual length.
    var runs: Bool {
        switch phase {
        case .model, .tool, .stalled: true
        case .agents: count == 0
        case .background, .done, .error, .limit, .question, .approval: false
        }
    }
    var waitsForAnswer: Bool { phase == .approval || phase == .question }
}

extension LiveReport.Wait {
    var color: Color {
        switch self {
        case .think, .answer: TrackColor.think
        case .write: TrackColor.write
        case .edit: TrackColor.edit
        case .run: TrackColor.run
        }
    }
    // An answer in progress is thinking until it shows what it is.
    var key: TrackKey { .wait(self == .answer ? .think : self) }
}

// Each kind has a color of its own. Gold, red and aqua ask for the user, so the common kinds stay
// calmer than they are, and the green leans to yellow to stay clear of aqua.
enum TrackColor {
    static let think = ink(0x7C7C88, 0x8D8D9A)
    static let write = ink(0x3A70F5, 0x2F6BF5)
    static let edit = ink(0xCC9CFA, 0x7427A4)
    static let run = ink(0x59AC51, 0x479D39)
    // The middle line of a row, and in the small marks beside a name.
    static let middle = ink(0x3A3942, 0xCDCED6)
    static let mark = ink(0x8F8D9C, 0x8B8D9A)
}

// What the legend and the sums name. The pointer over one name dims everything else in the rows.
enum TrackKey: Hashable { case wait(LiveReport.Wait), you, prompt, failed }

extension GraphicsContext {
    func outline(_ rect: CGRect, _ color: Color) {
        guard rect.width > 2 else { return fill([rect], color) }
        stroke(Path(rect.insetBy(dx: 0.5, dy: 0.5)), with: .color(color))
    }

    // What needs the user keeps its color, whatever the legend points at.
    func draw(_ marks: LaneMarks, lit: TrackKey?, width: CGFloat) {
        func tone(_ color: Color, _ key: TrackKey) -> Color { color.tone(key, lit: lit) }
        if !marks.alone { fill([CGRect(x: 0, y: marks.middle, width: width, height: 0.8)], TrackColor.middle) }
        let rest = marks.rest.map { ($0.line, $0.stop, tone($0.failed ? danger : aqua, .you)) }
        if let rest { fill([rest.0], rest.2) }
        for (wait, bars) in Dictionary(grouping: marks.bars, by: \.wait) {
            fill(bars.map(\.rect), tone(wait.color, wait.key))
        }
        for rect in marks.open { outline(rect, tone(LiveReport.Wait.answer.color, LiveReport.Wait.answer.key)) }
        if let rest, let stop = rest.1 { fill(Path(ellipseIn: stop), with: .color(rest.2)) }
        for (rect, stalled) in marks.late { fill([rect], stalled ? danger : gold) }
        if let held = marks.held {
            hatch(held, gold, gap: 6, width: 2.4)
            fill([CGRect(x: held.minX, y: held.minY, width: 2, height: held.height)], gold)
        }
        fill(marks.failures, tone(danger, .failed))
        let prompts = Path { path in
            for x in marks.prompts {
                path.addLines([CGPoint(x: x - 3, y: 1.5), CGPoint(x: x + 3, y: 1.5), CGPoint(x: x, y: 6)])
                path.closeSubpath()
            }
        }
        fill(prompts, with: .color(tone(primaryInk, .prompt)))
    }

    func hatch(_ rect: CGRect, _ color: Color, gap: CGFloat, width: CGFloat) {
        guard rect.width > 0 else { return }
        var inside = self
        inside.clip(to: Path(rect))
        let lines = Path { path in
            for x in stride(from: rect.minX - rect.height, to: rect.maxX, by: gap) {
                path.move(to: CGPoint(x: x, y: rect.maxY + 1))
                path.addLine(to: CGPoint(x: x + rect.height + 2, y: rect.minY - 1))
            }
        }
        inside.stroke(lines, with: .color(color), lineWidth: width)
    }

    func unknown(after axis: TimeAxis, height: CGFloat) {
        guard axis.clock.stale else { return }
        let x = axis.x(axis.clock.seen)
        hatch(CGRect(x: x, y: 0, width: axis.width - x, height: height), line, gap: 7, width: 2.2)
        fill([CGRect(x: x - 0.75, y: 0, width: 1.5, height: height)], gold)
    }
}

extension Color {
    func tone(_ key: TrackKey, lit: TrackKey?) -> Color { lit == nil || lit == key ? self : line.opacity(0.5) }
}

struct LaneTrack: View {
    let axis: TimeAxis
    let lit: TrackKey?
    let marks: (TimeAxis, CGFloat) -> LaneMarks

    var body: some View {
        Canvas { context, size in
            context.draw(marks(axis, size.height), lit: lit, width: size.width)
            context.unknown(after: axis, height: size.height)
        }.frame(width: axis.width).accessibilityHidden(true)
    }
}
