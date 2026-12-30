import SwiftUI

// The same columns for the header, every row and the panel below, so one time axis runs through all.
struct BoardLayout: Equatable {
    static let margin: CGFloat = 19
    let size: CGSize
    var gap: CGFloat { min(18, max(12, size.width * 0.013)) }
    var name: CGFloat { min(326, max(234, size.width * 0.118 + 123)) }
    var now: CGFloat { min(298, max(190, size.width * 0.14 + 58)) }
    var context: CGFloat { min(84, max(56, size.width * 0.06)) }
    var used: CGFloat { min(94, max(66, size.width * 0.068)) }
    var side: CGFloat { now + context + used + 2 * gap }
    var left: CGFloat { Self.margin + name + gap }
    var track: CGFloat { max(120, size.width - left - gap - side - Self.margin) }
    var head: CGFloat { min(56, max(42, size.height * 0.02 + 32)) }
    var lane: CGFloat { min(60, max(42, (43 + (size.height - 805) / 17).rounded())) }
    var panel: CGFloat { min(194, max(126, size.height * 0.1 + 72)) }
    var header: CGFloat { min(32, max(22, size.height * 0.02 + 9)) }
    var quiet: CGFloat { max(28, header) }

    func fitsQuiet(lanes: Int, groups: Int, occupied: CGFloat) -> Bool {
        let available = size.height - head - panel - 1.4 - occupied
        return CGFloat(groups) * header + quiet + CGFloat(lanes) * lane <= available
    }
}

struct MonitorPage: View {
    @ObservedObject var m: AppState
    @ObservedObject private var live: LiveStore
    @AppStorage("interval") private var interval = 3
    @State private var origin = Date()
    @State private var loaded: Need?

    init(m: AppState) {
        self.m = m
        live = m.live
    }

    private struct Need: Equatable {
        let revision, minutes: Int
        let paused: Bool
        // Every row is there while the view stands still.
        let opened: String?
    }
    private struct Cycle: Equatable {
        let need: Need
        // Nil while nothing refreshes on its own.
        let interval: Int?
    }
    private var need: Need {
        Need(
            revision: m.revision, minutes: m.view.live.minutes, paused: m.paused, opened: m.paused ? nil : live.opened)
    }
    private var running: Bool { live.visible && !m.paused }

    var body: some View {
        VStack(spacing: 0) {
            MonitorSessionTools(m: m)
            board.clipped()
        }
        .onExitCommand {
            if live.opened != nil { live.opened = nil } else { m.draftSearch = "" }
        }
    }

    private var board: some View {
        GeometryReader { geo in
            let layout = BoardLayout(size: geo.size)
            ZStack {
                if let report = live.report, let time = report.time,
                    let usage = LiveUsage(report, priced: m.view.live.priced)
                {
                    let ranking = m.view.live.order.ranking(report.lanes, priced: usage.priced)
                    // The timers tick between two reads.
                    TimelineView(.periodic(from: origin, by: running ? 1 : 3600)) { tick in
                        let clock = m.paused ? LiveClock.paused(report)
                            : .reading(report, at: tick.date.ms, failing: live.issue != nil)
                        MonitorBoard(
                            m: m, live: live, report: report, time: time, usage: usage, clock: clock, layout: layout, ranking: ranking)
                    }
                } else if let issue = live.issue {
                    Blank(title: "Could not read the sessions", reason: issue, icon: "exclamationmark.triangle")
                        .frame(maxHeight: .infinity)
                } else {
                    FirstRead()
                }
            }
            .onChange(of: layout.track, initial: true) { live.width = layout.track }
            // This page stays live behind other apps, for as long as it can be seen.
            .task(id: Cycle(need: need, interval: running ? interval : nil)) {
                let need = need
                guard running || live.report == nil || loaded != need else { return }
                repeat {
                    if await m.loadLive() { loaded = need }
                    do { try await Task.sleep(for: .seconds(interval)) } catch { return }
                } while running
            }
        }
        .onAppear { live.open() }
    }
}

// The first read takes a tenth of a second, so only a slow one shows that it goes on.
private struct FirstRead: View {
    @State private var slow = false

    var body: some View {
        ProgressView("Reading sessions…").opacity(slow ? 1 : 0).frame(maxWidth: .infinity, maxHeight: .infinity)
            .task {
                do { try await Task.sleep(for: .milliseconds(300)) } catch { return }
                slow = true
            }
    }
}

private struct MonitorBoard: View {
    @ObservedObject var m: AppState
    @ObservedObject var live: LiveStore
    let report: LiveReport
    let time: LiveTime
    let usage: LiveUsage
    let clock: LiveClock
    let layout: BoardLayout
    let ranking: [String]?
    // Not a StateObject, which would draw the whole page again for every move.
    @State private var pointer = BoardPointer()
    @State private var lit: TrackKey?
    @State private var showQuiet: Bool?
    @State private var cursor: String?
    @State private var keyboardCursor = false
    @State private var detailHeight: CGFloat = 0
    @State private var below = 0
    @FocusState private var focused: Bool
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.displayScale) private var scale

    private enum Entry: Identifiable {
        case header(LaneState.Group, Int)
        case lane(LiveReport.Lane)
        case quiet([LiveReport.Lane], Bool)
        var id: String {
            switch self {
            case .header(let group, _): group.title
            case .lane(let lane): lane.id
            case .quiet: LaneState.Group.quiet.title
            }
        }
        var lane: String? { if case .lane(let lane) = self { lane.id } else { nil } }
    }

    private var term: String { m.query.search.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func entries(_ board: LaneBoard, strips: Int) -> [Entry] {
        var entries = [Entry]()
        let quiet: [LiveReport.Lane]
        if let ranking {
            let rows = board.ranked(pointer.ranking ?? ranking)
            entries = rows.active.map(Entry.lane)
            quiet = rows.quiet
        } else {
            for group in [LaneState.Group.needs, .yours, .working] where !board[group].isEmpty {
                entries.append(.header(group, board[group].count))
                entries += board[group].map(Entry.lane)
            }
            quiet = board[.quiet]
        }
        // A computer that went silent is worth a look, so its rows do not fold with the quiet ones.
        entries += quiet.filter(\.outdated).map(Entry.lane)
        let folded = quiet.filter { !$0.outdated }
        if !folded.isEmpty {
            let groups = entries.count { $0.lane == nil }
            let hasDetail = entries.contains { entry in
                if case .lane(let lane) = entry { return shows(lane) }
                return false
            }
            let occupied = CGFloat(strips) * Self.strip + (hasDetail ? detailHeight : 0)
            let fits = layout.fitsQuiet(lanes: entries.count - groups + folded.count, groups: groups, occupied: occupied)
            let open = !term.isEmpty || (showQuiet ?? (fits || folded.contains { $0.id == live.opened }))
            entries.append(.quiet(folded, open))
            if open { entries += folded.map(Entry.lane) }
        }
        return entries
    }

    // The lines of a row come with the next report after a click on it.
    private func shows(_ lane: LiveReport.Lane) -> Bool { live.opened == lane.id && (lane.timeline?.detail != nil || lane.remote) }

    // Where each session row starts, to count the ones below the fold.
    private func tops(_ entries: [Entry]) -> [CGFloat] {
        var y: CGFloat = 0
        return entries.compactMap { entry in
            let top = y
            switch entry {
            case .header: y += layout.header
            case .quiet: y += layout.quiet
            case .lane(let lane): y += layout.lane + (shows(lane) ? detailHeight : 0)
            }
            return entry.lane == nil ? nil : top
        }
    }

    var body: some View {
        let minutes = live.zoom.preview ?? (live.issue == nil ? m.view.live.minutes : report.minutes)
        let axis = TimeAxis(clock: clock, minutes: minutes, width: layout.track, scale: scale)
        let current = LaneBoard(report)
        let board = current.keeping(pointer.order)
        let shown = board.matching(term)
        let missed = board[.needs].count - shown[.needs].count
        let strips = (warns ? 1 : 0) + (missed > 0 ? 1 : 0)
        let entries = entries(shown, strips: strips)
        VStack(spacing: 0) {
            if warns { warning }
            if missed > 0 { hidden(missed) }
            BoardHead(m: m, layout: layout, axis: axis, lit: $lit)
            Hairline()
            list(entries, axis: axis)
                .onContinuousHover { phase in
                    if case .active = phase { pointer.hold(current.order, ranking: ranking) } else { pointer.release() }
                }
                .overlay(alignment: .bottom) { if below > 0 { more } }
            Hairline()
            BoardPanel(
                time: time, usage: usage, axis: axis, layout: layout, pointer: pointer, lit: $lit,
                paired: (report.computers?.count ?? 0) > 1, behind: report.behind ?? [])
        }
        .background(alignment: .topLeading) {
            let top = CGFloat(strips) * Self.strip
            TimelineWheel { delta, precise in
                live.zoom.scroll(delta, precise: precise, in: m)
            }
            .frame(width: layout.track, height: max(0, layout.size.height - top))
            .offset(x: layout.left, y: top)
        }
        .simultaneousGesture(
            MagnifyGesture(minimumScaleDelta: 0.005)
                .onChanged { value in live.zoom.magnify(value.magnification, from: m.minutes) }
                .onEnded { _ in live.zoom.finish(in: m) })
        .onDisappear { live.zoom.cancel() }
        .overlay(alignment: .topLeading) {
            BoardCursor(
                pointer: pointer, report: report, time: time, usage: usage, axis: axis, layout: layout,
                top: CGFloat(strips) * Self.strip + layout.head)
        }
        .coordinateSpace(.named(BoardPointer.space))
    }

    // A first start has nothing to look back on. The list says so.
    private var warns: Bool { clock.seen > 0 && (clock.stale || (m.paused && live.issue != nil)) }

    private var warning: some View {
        strip {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold)
            Text("Data stops at \(lastSeen)").fontWeight(.semibold).fixedSize()
            Text("Agents may have moved on since. The rows show what was seen last.")
                .foregroundStyle(secondaryInk).lineLimit(1)
            Spacer(minLength: 0)
            if live.issue != nil {
                Button("Try again") { m.refresh() }.buttonStyle(GlassCommand()).fixedSize()
            } else if m.collection?.state == .paused {
                Button("Start collector") { m.control(.start) }.buttonStyle(GlassCommand()).fixedSize()
                    .disabled(m.busy)
            }
        }.help(live.issue ?? "The collector reads what your agents write. Nothing new is read until it runs.")
    }

    private var lastSeen: String {
        clock.now - clock.seen < 12 * 3_600_000 ? clockTime(clock.seen) : stamp(clock.seen)
    }

    private func hidden(_ count: Int) -> some View {
        strip {
            Image(systemName: LaneState.Group.needs.icon).foregroundStyle(gold)
            Text(needsLabel(count)).fontWeight(.semibold).fixedSize()
            Text("Hidden by the filter").foregroundStyle(secondaryInk).lineLimit(1)
            Spacer(minLength: 0)
            Button("Show all") { m.draftSearch = "" }.buttonStyle(GlassCommand()).fixedSize()
        }
    }

    private static let strip: CGFloat = 40
    private func strip(@ViewBuilder _ content: () -> some View) -> some View {
        HStack(spacing: 8, content: content).font(.system(size: 12.5)).padding(.horizontal, BoardLayout.margin)
            .frame(height: Self.strip).background(gold.opacity(0.09)).overlay(alignment: .bottom) { Hairline() }
    }

    @ViewBuilder private func scrollingRows<Rows: View>(tops: [CGFloat], @ViewBuilder rows: () -> Rows) -> some View {
        let remaining: @Sendable (CGFloat) -> Int = { bottom in tops.count { $0 + 20 > bottom } }
        if #available(macOS 15, *) {
            ScrollView(content: rows)
                .onScrollGeometryChange(for: Int.self) { remaining($0.visibleRect.maxY) } action: { _, count in
                    below = count
                }
        } else {
            ScrollView {
                rows().onGeometryChange(for: Int.self) { content in
                    // Measure the viewport in the rows' coordinates, including the scroll offset.
                    guard let viewport = content.bounds(of: .scrollView) else { return 0 }
                    return remaining(viewport.maxY)
                } action: { below = $0 }
            }
        }
    }

    private func list(_ entries: [Entry], axis: TimeAxis) -> some View {
        let tops = tops(entries)
        let lanes = entries.compactMap(\.lane)
        return ScrollViewReader { scroll in
            scrollingRows(tops: tops) {
                VStack(spacing: 0) {
                    ForEach(entries) { row($0, axis: axis) }
                    if entries.isEmpty { empty }
                }.animation(still ? nil : .snappy(duration: 0.28), value: entries.map(\.id))
            }
            .scrollIndicators(.never)
            .onChange(of: m.view.live.order) { _, _ in
                pointer.release()
                pointer.spot = nil
                if let top = entries.first?.id { scroll.scrollTo(top, anchor: .top) }
            }
            .focusable().focused($focused).focusEffectDisabled()
            .onMoveCommand { direction in
                guard direction == .up || direction == .down, !lanes.isEmpty else { return }
                let step = direction == .down ? 1 : -1
                let next = cursor.flatMap(lanes.firstIndex).map { $0 + step } ?? (step > 0 ? 0 : lanes.count - 1)
                let lane = lanes[min(lanes.count - 1, max(0, next))]
                cursor = lane
                keyboardCursor = true
                scroll.scrollTo(lane)
            }
            .onKeyPress(keys: [.return, .space]) { _ in
                guard let cursor, lanes.contains(cursor) else { return .ignored }
                keyboardCursor = true
                live.opened = live.opened == cursor ? nil : cursor
                return .handled
            }
        }
    }

    @ViewBuilder private func row(_ entry: Entry, axis: TimeAxis) -> some View {
        switch entry {
        case .header(let group, let count):
            HStack(spacing: 7) {
                Image(systemName: group.icon).font(.system(size: 11.5))
                    .foregroundStyle(clock.stale ? secondaryInk : group.tint)
                Text(group.title).fontWeight(.semibold)
                Text("\(count)").fontWeight(.semibold).monospacedDigit().foregroundStyle(secondaryInk)
            }.font(.system(size: 12)).help(group.note).padding(.horizontal, BoardLayout.margin)
                .frame(maxWidth: .infinity, alignment: .leading).frame(height: layout.header)
                .background(secondaryInk.opacity(0.06))
                .overlay(alignment: .bottom) { Hairline() }.accessibilityElement(children: .combine)
        case .quiet(let lanes, let open):
            quiet(lanes, open: open)
        case .lane(let lane):
            let axis = axis.known(for: lane)
            VStack(spacing: 0) {
                LaneRow(
                    lane: lane, axis: axis, layout: layout, usage: usage, sort: m.view.live.order.field, open: shows(lane),
                    focused: focused && keyboardCursor && cursor == lane.id, lit: lit, pointer: pointer,
                    toggle: {
                        cursor = lane.id
                        keyboardCursor = false
                        focused = true
                        live.opened = live.opened == lane.id ? nil : lane.id
                    },
                    done: { mark(lane, done: true) }
                ).contextMenu {
                    Button("Open in " + Page.request.title) { m.openRequests(for: lane) }
                    if lane.state.marked && !lane.outdated {
                        let quiet = lane.state.group == .quiet
                        Button(quiet ? "Move back from Quiet" : "Undo Done") { mark(lane, done: false) }
                    }
                    if !lane.outdated, lane.state.group == .needs || lane.state.group == .yours
                        || (lane.state.group == .working && lane.state.phase == .limit) {
                        Button("Move to Quiet") { mark(lane, done: true) }
                    }
                }
                if shows(lane) {
                    LaneDetail(lane: lane, axis: axis, layout: layout, lit: lit, pointer: pointer) {
                        m.openRequests(for: lane)
                    }.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { detailHeight = $0 }
                }
            }
        }
    }

    // The row leaves its group at once, even under the pointer.
    private func mark(_ lane: LiveReport.Lane, done: Bool) {
        Task {
            await m.mark(lane, done: done)
            pointer.release()
        }
    }

    private func quiet(_ lanes: [LiveReport.Lane], open: Bool) -> some View {
        let names = lanes.prefix(3).map(\.name).joined(separator: "  ·  ")
        return Button { showQuiet = !open } label: {
            HStack(spacing: layout.gap) {
                HStack(spacing: 7) {
                    Image(systemName: LaneState.Group.quiet.icon).font(.system(size: 12))
                    Text(LaneState.Group.quiet.title).fontWeight(.semibold)
                    Text("\(lanes.count)").monospacedDigit()
                }.help(LaneState.Group.quiet.note).frame(width: layout.name, alignment: .leading)
                if !open {
                    Text(names + (lanes.count > 3 ? "  ·  \(lanes.count - 3) more" : "")).lineLimit(1)
                }
                Spacer(minLength: 0)
                if term.isEmpty {
                    HStack(spacing: 6) {
                        Image(systemName: open ? "chevron.up" : "chevron.down").font(.system(size: 11, weight: .medium))
                        Text(open ? "Hide" : "Show")
                    }.fixedSize()
                }
            }.font(.system(size: 12)).foregroundStyle(secondaryInk).padding(.horizontal, BoardLayout.margin)
                .frame(height: layout.quiet).contentShape(Rectangle())
        }.buttonStyle(.plain).disabled(!term.isEmpty).modifier(HoverRow()).background(secondaryInk.opacity(0.06))
            .accessibilityValue(open ? "Expanded" : "Folded")
    }

    private var empty: Blank {
        if !term.isEmpty {
            return Blank(
                title: "No matching sessions", reason: "Try another name, or clear the filter.", icon: "magnifyingglass")
        }
        return clock.stale
            ? Blank(
                title: "Nothing was recorded " + report.sessionPeriod,
                reason: "Start the collector to follow your agents.", icon: Page.monitor.icon)
            : Blank(
                title: "No agent has run " + report.sessionPeriod,
                reason: "New sessions show up here as soon as an agent starts.", icon: Page.monitor.icon)
    }

    private var more: some View {
        Text("\(below) more below").font(.system(size: 11.5, weight: .semibold)).monospacedDigit()
            .padding(.horizontal, 11).frame(height: 24)
            .modifier(FloatingGlass())
            .padding(.bottom, 10).allowsHitTesting(false)
    }
}

// A mark of the timeline beside its name. Work sits above or below the middle line, as in the rows.
struct TrackSwatch: View {
    static let width: CGFloat = 11
    let key: TrackKey

    var body: some View {
        Canvas { context, size in
            let middle = size.height / 2
            switch key {
            case .wait(let wait):
                context.fill([CGRect(x: 0, y: middle - 0.5, width: size.width, height: 1)], TrackColor.mark)
                let mark = CGRect(x: 0, y: wait == .run ? middle + 0.5 : 0, width: size.width, height: middle - 0.5)
                if wait == .answer { context.outline(mark, wait.color) } else { context.fill([mark], wait.color) }
            case .you:
                context.fill([CGRect(x: 0, y: middle - 0.8, width: size.width, height: 1.6)], aqua)
                context.fill(Path(ellipseIn: CGRect(x: 0.2, y: middle - 2.8, width: 5.6, height: 5.6)), with: .color(aqua))
            case .prompt:
                let corners = [CGPoint(x: 0, y: middle - 2.5), CGPoint(x: 7, y: middle - 2.5), CGPoint(x: 3.5, y: middle + 2)]
                context.fill(Path { $0.addLines(corners) }, with: .color(primaryInk))
            case .failed: context.fill([CGRect(x: 0, y: middle - 3, width: 2.5, height: 6)], danger)
            }
        }.frame(width: key == .prompt ? 7 : key == .failed ? 2.5 : Self.width, height: 13).accessibilityHidden(true)
    }
}

extension View {
    // The pointer over a name dims everything else in the rows.
    func lights(_ key: TrackKey, _ lit: Binding<TrackKey?>) -> some View {
        contentShape(Rectangle()).onHover { over in
            // The next name can take over before this one is left.
            if over { lit.wrappedValue = key } else if lit.wrappedValue == key { lit.wrappedValue = nil }
        }
    }
}

struct TrackLegend: View {
    @Binding var lit: TrackKey?
    var paired = false

    var body: some View {
        ViewThatFits(in: .horizontal) {
            keys(grouped: true)
            keys(grouped: false)
            keys(grouped: false, short: true)
        }.font(.system(size: 11.5))
    }

    private func keys(grouped: Bool, short: Bool = false) -> some View {
        HStack(spacing: grouped ? 9 : 7) {
            if grouped { side("Server") }
            key(.wait(.think), short ? "Think" : LiveReport.Wait.think.title, LiveReport.Wait.think.note)
            key(.wait(.write), short ? "Write" : LiveReport.Wait.write.title, LiveReport.Wait.write.note)
            key(.wait(.edit), short ? "Edit" : LiveReport.Wait.edit.title, LiveReport.Wait.edit.note)
            if grouped { side(paired ? "Your computers" : "Local").padding(.leading, 5) }
            key(.wait(.run), short ? "Run" : LiveReport.Wait.run.title, LiveReport.Wait.run.note)
            key(.prompt, "Prompt", "Prompt timestamp").padding(.leading, grouped ? 5 : 0)
            key(.failed, "Failed", "A call returned an error.")
        }.fixedSize()
    }

    private func side(_ name: String) -> some View {
        Text(name).fontWeight(.semibold).foregroundStyle(primaryInk)
    }

    private func key(_ key: TrackKey, _ name: String, _ note: String) -> some View {
        HStack(spacing: 5) {
            TrackSwatch(key: key)
            Text(name).foregroundStyle(lit == key ? primaryInk : secondaryInk)
        }.help(note).lights(key, $lit)
    }
}

private struct BoardHead: View {
    @ObservedObject var m: AppState
    let layout: BoardLayout
    let axis: TimeAxis
    @Binding var lit: TrackKey?

    var body: some View {
        HStack(spacing: layout.gap) {
            MonitorColumn(selection: $m.view.live, field: .title, width: layout.name)
            ZStack(alignment: .topLeading) {
                TrackLegend(lit: $lit, paired: (m.live.report?.computers?.count ?? 0) > 1).padding(.top, (layout.head - 36) / 2)
                times
            }.font(.system(size: 11.5)).frame(width: layout.track, height: layout.head)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 3)
                        .onChanged { value in m.live.zoom.drag(value.translation.width, from: m.minutes) }
                        .onEnded { _ in m.live.zoom.finish(in: m) })
                .help("Pinch or drag horizontally to zoom the timeline, or hold ⌘ and scroll")
            MonitorColumn(selection: $m.view.live, field: .elapsed, width: layout.now)
            MonitorColumn(selection: $m.view.live, field: .context, width: layout.context)
            MonitorColumn(selection: $m.view.live, field: .usage, width: layout.used)
        }.font(.system(size: 12, weight: .medium)).foregroundStyle(secondaryInk)
            .padding(.horizontal, BoardLayout.margin).background(secondaryInk.opacity(0.04))
    }

    private var times: some View {
        let y = layout.head / 2 + 10
        let seen = axis.x(axis.clock.seen)
        return ZStack(alignment: .topLeading) {
            ForEach(Array(axis.ticks.enumerated()), id: \.offset) { i, tick in
                // Leave room for a long start label and the clock at the right end.
                let crowded = i == 1 && axis.width < 440 && axis.minutes >= 600 && axis.minutes % 60 != 0
                if !crowded && tick.x < axis.width - (m.paused ? 120 : 45) {
                    Text(tick.label).monospacedDigit().fixedSize()
                        .frame(width: 0, alignment: i == 0 ? .leading : .center).position(x: tick.x, y: y)
                }
            }
            if axis.clock.stale && axis.width - seen > 64 && seen > 60 {
                Text("last data").foregroundStyle(gold).fixedSize().position(x: seen, y: y)
            }
            HStack(spacing: 5) {
                if m.paused {
                    Text("Paused \(clockTime(axis.clock.now))").foregroundStyle(gold)
                } else {
                    if !axis.clock.stale { Circle().fill(aqua).frame(width: 7, height: 7) }
                    Text("now").foregroundStyle(primaryInk)
                }
            }.fontWeight(.semibold).monospacedDigit().fixedSize()
                .frame(width: axis.width, height: 14, alignment: .trailing).position(x: axis.width / 2, y: y)
        }
    }
}
