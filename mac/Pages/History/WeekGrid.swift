import SwiftUI

// The calendar, usage bars and work hours share a baseline and use the same geometry for hover.
struct HistoryLayout: Equatable {
    let height: CGFloat
    var row: CGFloat { min(28, max(16, (height * 0.021).rounded())) }
    var plot: CGFloat { 7 * row }
    var spacing: CGFloat { height < 820 ? 6 : 10 }
    var padding: EdgeInsets {
        let y = min(18, max(8, height * 0.03 - 13))
        return EdgeInsets(top: y, leading: 19, bottom: y, trailing: 19)
    }
    var panel: CGFloat { padding.top + padding.bottom + 27 + CalendarAxis.height + plot + PlotFooterSize.height + 2 * spacing }
    var daily: CGFloat { min(390, max(230, 0.35 * height)) }
    var dailyInset: CGFloat { min(16, max(8, 0.02 * height - 4)) }
    var rank: CGFloat { min(62, max(42, height * 0.06)) }
    func kpi(day: Bool) -> CGFloat { day ? min(110, max(84, 0.12 * height)) : min(96, max(72, 0.1 * height)) }
}

extension EnvironmentValues {
    var historyLayout: HistoryLayout { HistoryLayout(height: dashboardHeight) }
}

// Cells under each other are weekdays, from Monday. The calendar has a column for each week, the hours one for each hour.
struct WeekGrid {
    static let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    let rowHeight: CGFloat
    let step: CGFloat
    let columns: Int
    var gap: CGFloat { min(2.4, step * 0.18) }

    init(width: CGFloat, columns: Int, rowHeight: CGFloat) {
        self.rowHeight = rowHeight
        self.columns = columns
        step = (width - CalendarAxis.inset) / CGFloat(columns)
    }

    func rect(column: Int, row: Int) -> CGRect {
        CGRect(
            x: CalendarAxis.inset + CGFloat(column) * step + gap / 2, y: CGFloat(row) * rowHeight + 1.5,
            width: step - gap, height: rowHeight - 3)
    }

    func path(column: Int, row: Int) -> Path {
        Path(roundedRect: rect(column: column, row: row), cornerRadius: min(4, step * 0.22))
    }

    func ring(_ path: Path, in context: GraphicsContext) {
        context.stroke(path, with: .color(pane), lineWidth: min(3, step * 0.45))
        context.stroke(path, with: .color(primaryInk), lineWidth: min(1.5, step * 0.24))
    }

    func hit(_ point: CGPoint) -> (column: Int, row: Int)? {
        let column = Int(floor((point.x - CalendarAxis.inset) / step)), row = Int(floor(point.y / rowHeight))
        return (0..<columns).contains(column) && (0..<7).contains(row) ? (column, row) : nil
    }
}

struct WeekdayNames: View {
    @Environment(\.historyLayout) private var layout
    var body: some View {
        ForEach(WeekGrid.days.indices, id: \.self) { i in
            Text(WeekGrid.days[i]).font(.system(size: 11)).foregroundStyle(secondaryInk)
                .frame(height: layout.row).offset(y: CGFloat(i) * layout.row)
        }
    }
}

enum PlotFooterSize {
    static let row: CGFloat = 23
    static let spacing: CGFloat = 3
    static let height = 2 * row + spacing
}

struct PlotFooter<Key: View, Facts: View, Reading: View>: View {
    @ViewBuilder let key: Key
    @ViewBuilder let facts: Facts
    @ViewBuilder let reading: Reading?

    var body: some View {
        VStack(alignment: .leading, spacing: PlotFooterSize.spacing) {
            HStack(spacing: 20) { key }.frame(height: PlotFooterSize.row)
            ZStack(alignment: .leading) {
                facts.opacity(reading == nil ? 1 : 0).accessibilityHidden(reading != nil)
                reading
            }.frame(maxWidth: .infinity, alignment: .leading).frame(height: PlotFooterSize.row)
        }
        .font(.system(size: 12)).monospacedDigit().lineLimit(1).padding(.leading, CalendarAxis.inset)
    }
}

// Candidate totals ordered widest-first; the first that fits is shown.
struct RangeTotals {
    var texts = [""]
    var help = ""
}

struct PlotFacts<Marks: View>: View {
    let totals: RangeTotals
    @ViewBuilder let marks: Marks

    var body: some View {
        ViewThatFits(in: .horizontal) {
            ForEach(totals.texts, id: \.self) { text in
                HStack(spacing: 20) {
                    Text(text).hintLabel().help(totals.help)
                    Spacer(minLength: 0)
                    marks
                }
            }
        }
    }
}
