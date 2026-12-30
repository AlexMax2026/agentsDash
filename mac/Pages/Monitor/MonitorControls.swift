import SwiftUI

struct MonitorActions: View {
    @ObservedObject var m: AppState

    var body: some View {
        Segments(items: UsageUnit.allCases.map(\.rawValue), value: Binding(
            get: { m.view.live.priced ? UsageUnit.value.rawValue : UsageUnit.tokens.rawValue },
            set: { m.view.live.priced = $0 == UsageUnit.value.rawValue }))
            .accessibilityLabel("Unit")
    }
}

struct MonitorSessionTools: View {
    static let height: CGFloat = 40
    @ObservedObject var m: AppState

    var body: some View {
        HStack(spacing: 12) {
            Text("Sessions").font(.system(size: 13, weight: .semibold))
            PageSearch(m: m, prompt: "Filter sessions").frame(width: 220)
            Spacer()
            MonitorSortPicker(selection: $m.view.live)
        }.font(.system(size: 12.5, weight: .medium)).padding(.horizontal, BoardLayout.margin).frame(height: Self.height)
    }
}

// Outstanding sessions, shown beside Monitor in the sidebar.
struct NeedsBadge: View {
    @ObservedObject var m: AppState
    @ObservedObject private var live: LiveStore

    init(m: AppState) {
        self.m = m
        live = m.live
    }

    var body: some View {
        if let needs = m.needs, needs > 0 {
            Text("\(needs)").font(.system(size: 11, weight: .bold)).monospacedDigit()
                .foregroundStyle(ink(0x151722, 0xFFFFFF)).padding(.horizontal, 5).frame(minWidth: 17, minHeight: 17)
                .background(gold, in: Capsule()).fixedSize()
                .accessibilityLabel(needsLabel(needs))
        }
    }
}

struct LiveFooter: View {
    @ObservedObject var live: LiveStore
    let refresh: () -> Void

    var body: some View {
        if let report = live.report {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) {
                    UpdatedButton(time: report.now, refresh: refresh)
                    Hairline(vertical: true).frame(height: 14)
                    Text(countLabel(report.lanes.count, "session") + " " + report.sessionPeriod).hintLabel()
                }.fixedSize()
                UpdatedButton(time: report.now, refresh: refresh).fixedSize()
                Color.clear.frame(width: 0, height: 0)
            }.layoutPriority(-1)
        }
    }
}

struct MonitorSortPicker: View {
    @Binding var selection: LiveSelection

    var body: some View {
        let order = selection.order
        let grouped = order.field == .status
        let label = order.field.label(priced: selection.priced)
        HStack(spacing: 0) {
            Menu {
                ForEach(MonitorOrder.Field.allCases, id: \.self) { field in
                    if [.prompt, .project, .running].contains(field) { Divider() }
                    let active = field == order.field
                    let name = field.label(priced: selection.priced)
                    let detail = field.direction(ascending: active ? order.ascending : field.alphabetical)
                    Button {
                        if !active { selection.order = order.selecting(field) }
                    } label: {
                        if active { Image(systemName: "checkmark") }
                        Text(name + "    " + detail)
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    if grouped { Image(systemName: "arrow.up.arrow.down") }
                    Text(label)
                    Image(systemName: "chevron.down").font(.system(size: 11))
                }.padding(.horizontal, 8).frame(height: 28).contentShape(Rectangle())
                    .modifier(ToolFill())
            }.toolMenu().help("Sort sessions").accessibilityLabel("Sort sessions by")
                .accessibilityValue(label + ", " + order.field.direction(ascending: order.ascending))
            if !grouped {
                Hairline(vertical: true).frame(height: 13)
                let reverse = "Reverse order · " + order.field.direction(ascending: !order.ascending)
                Button { selection.order.ascending.toggle() } label: {
                    Image(systemName: order.ascending ? "arrow.up" : "arrow.down")
                        .font(.system(size: 12, weight: .semibold)).padding(.horizontal, 7)
                        .frame(height: 28).contentShape(Rectangle()).modifier(ToolFill())
                }.buttonStyle(.plain).help(reverse).accessibilityLabel(reverse)
            }
        }
        .foregroundStyle(grouped ? primaryInk : aqua)
        .background((grouped ? secondaryInk : aqua).opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
        .fixedSize()
    }
}

struct MonitorColumn: View {
    @Binding var selection: LiveSelection
    let field: MonitorOrder.Field
    let width: CGFloat

    var body: some View {
        let order = selection.order
        let active = field == order.field
        let numeric = field == .usage || field == .context
        let label = field.label(priced: selection.priced)
        let title = field == .title ? "Session" : field == .elapsed ? "Now" : label
        let next = order.selecting(field)
        let action = (active ? "Reverse order" : "Sort by " + label) + " · " + field.direction(ascending: next.ascending)
        let arrow = Image(systemName: active ? (order.ascending ? "arrow.up" : "arrow.down") : "chevron.up.chevron.down")
            .font(.system(size: 11, weight: .medium))
        Button { selection.order = next } label: {
            HStack(spacing: 3) {
                if numeric { arrow }
                Text(title)
                if !numeric { arrow }
            }.fixedSize().frame(height: 24).contentShape(Rectangle())
        }
        .frame(width: width, alignment: numeric ? .trailing : .leading)
        .buttonStyle(.plain).foregroundStyle(active ? aqua : secondaryInk)
        .help(action + (field == .usage ? "\nSince each session started, subagents included" : ""))
        .accessibilityLabel(title + ", " + action)
        .accessibilityAddTraits(active ? .isSelected : [])
    }
}
