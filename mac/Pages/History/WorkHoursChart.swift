import SwiftUI

struct WorkHoursChart: View {
    @Environment(\.historyLayout) private var layout
    private struct ReadKey: Hashable {
        let scope: WorkScope
        let stored: String
        let revision: Int
    }

    @ObservedObject var m: AppState
    @ObservedObject var store: WorkHoursStore
    @State private var over: Int?

    // One hue that no model uses.
    private static let shades = [SeriesTone.empty] + [
        ink(0x3F2B66, 0xE6D8FF), ink(0x5F4496, 0xC9A9FF), ink(0x8261C4, 0xA581EA),
        ink(0xA581EA, 0x8261C4), ink(0xC9A9FF, 0x5F4496), ink(0xE6D8FF, 0x3F2B66),
    ]

    var body: some View {
        let scope = m.workScope
        let hours = store.hours(for: scope)
        let levels = hours?.levels ?? Array(repeating: 0, count: 7 * WorkHours.columns)
        let hover = hours == nil ? nil : over
        VStack(alignment: .leading, spacing: layout.spacing) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 0) {
                    Text("Working time").font(.headline)
                    Text("All history").hintLabel()
                }.lineLimit(1).fixedSize()
                Spacer(minLength: 0)
                if let hours, let since = hours.since { sum(hours.total, since: since) }
            }.frame(height: 27)
            VStack(spacing: 0) {
                axis
                grid(levels, hover: hover)
            }
            PlotFooter {
                if let hours, hours.total > 0 {
                    IntensityBar(
                        shades: Self.shades, level: hover.map { levels[$0] },
                        top: number(hours.top), unit: "messages",
                        help: "Shade shows how many messages you sent in that hour, over all weeks.")
                } else if hours != nil {
                    Text("No messages").hintLabel()
                } else {
                    Text(store.failed ? "Could not read your messages." : "Reading your messages…").hintLabel()
                }
            } facts: {
                if let hours, let day = hours.busiestDay, let peak = hours.peak {
                    HStack(spacing: 6) {
                        Text("Busiest day " + WeekGrid.days[day])
                        Text("·")
                        Text("Peak " + WorkHours.name(peak))
                    }.foregroundStyle(secondaryInk)
                }
            } reading: {
                if let hours, let hover {
                    let cell = hours.cells[hover]
                    HStack(spacing: 6) {
                        Text(WorkHours.name(hover)).foregroundStyle(secondaryInk)
                        Text(countLabel(cell.messages, "message")).fontWeight(.semibold)
                        if cell.days > 0 {
                            Text("·  on " + countLabel(cell.days, "day")).foregroundStyle(secondaryInk)
                        }
                    }
                }
            }
        }
        .padding(layout.padding)
        .task(id: ReadKey(scope: scope, stored: m.stored, revision: m.revision)) { await store.load(scope) }
        .onReceive(m.refreshed.$date.dropFirst()) { _ in
            if store.failed { Task { await store.load(scope) } }
        }
    }

    private func sum(_ total: Int, since: Date) -> some View {
        let month = " since " + since.formatted(.dateTime.month(.abbreviated).year())
        return ViewThatFits(in: .horizontal) {
            Text(countLabel(total, "message") + month)
            Text(number(total) + month)
        }.hintLabel().monospacedDigit().lineLimit(1)
            .help("Messages you sent, over all history. Tokens would also count the hours in which agents work alone. "
                + "Notices from the agent and messages between sessions are left out.")
    }

    private var axis: some View {
        Canvas { context, size in
            let step = (size.width - CalendarAxis.inset) / CGFloat(WorkHours.columns)
            for hour in stride(from: 0, to: WorkHours.columns, by: 6) {
                context.draw(
                    Text(WorkHours.clock(hour)).font(.system(size: 11)).foregroundColor(secondaryInk),
                    at: CGPoint(x: CalendarAxis.inset + CGFloat(hour) * step + 1, y: 7), anchor: .leading)
            }
        }.frame(height: CalendarAxis.height).accessibilityHidden(true)
    }

    private func grid(_ levels: [Int], hover: Int?) -> some View {
        GeometryReader { geo in
            let cells = WeekGrid(width: geo.size.width, columns: WorkHours.columns, rowHeight: layout.row)
            ZStack(alignment: .topLeading) {
                WeekdayNames()
                Canvas { context, _ in
                    for i in levels.indices {
                        let path = cells.path(column: i % WorkHours.columns, row: i / WorkHours.columns)
                        context.fill(path, with: .color(Self.shades[levels[i]]))
                        if hover == i { cells.ring(path, in: context) }
                    }
                }.contentShape(Rectangle())
                    .onContinuousHover { phase in
                        if case .active(let point) = phase, let cell = cells.hit(point) {
                            over = cell.row * WorkHours.columns + cell.column
                        } else {
                            over = nil
                        }
                    }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Messages you sent by weekday and hour")
                    .accessibilityValue(store.hours(for: m.workScope)?.peak.map { "Peak " + WorkHours.name($0) } ?? "")
            }
        }.frame(height: layout.plot)
    }
}
