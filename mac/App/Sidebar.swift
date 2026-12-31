import SwiftUI

struct DashboardLayout {
    static let minimum = CGSize(width: 996, height: 610)
    static let railWidth: CGFloat = 48
    static let expandedWidth: CGFloat = 144
    // Keep the toggle beside the system window controls at every sidebar width.
    static let toggleX: CGFloat = 86
    static let toggleSize: CGFloat = 30
    static let toggleEnd = toggleX + toggleSize
    static let railToolbarInset = toggleEnd + 12 - railWidth
    static let minimumReportWidth: CGFloat = 940
    let size: CGSize
    // Only a window without an explicit preference follows the available width.
    let collapsed: Bool?
    var rail: Bool { collapsed ?? (size.width < Self.minimumReportWidth + Self.expandedWidth) }
    var sidebar: CGFloat { rail ? Self.railWidth : Self.expandedWidth }
    var bodyWidth: CGFloat { size.width - sidebar }
    var reportWidth: CGFloat { max(Self.minimumReportWidth, bodyWidth) }
    var itemHeight: CGFloat { min(40, max(35, 0.03 * size.height + 15)) }
    var headingHeight: CGFloat { min(46, max(36, 0.04 * size.height + 10)) }
}

extension EnvironmentValues {
    @Entry var dashboardWidth: CGFloat = 940
    @Entry var dashboardHeight: CGFloat = 710
    @Entry var dashboardRail = false
    @Entry var dashboardToolbar = false
}

// A temporary label panel never changes the width reserved for the report.
enum SidebarPeek {
    case closed, hover

    mutating func enterNavigation(rail: Bool, dragging: Bool) {
        if rail && !dragging { self = .hover }
    }
}

struct Sidebar: View {
    @ObservedObject var m: AppState
    let layout: DashboardLayout
    @Binding var collapsed: Bool?
    @Binding var peek: SidebarPeek
    enum Focus: Hashable { case toggle, page(Page) }
    @FocusState.Binding var focus: Focus?
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private var labels: Bool { !layout.rail || peek != .closed }
    private var toggleLabel: String { layout.rail ? "Pin sidebar" : "Collapse sidebar" }
    private var panelWidth: CGFloat { labels ? DashboardLayout.expandedWidth : DashboardLayout.railWidth }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            secondaryInk.opacity(0.045).frame(width: layout.sidebar, height: 48)
                .allowsHitTesting(false)
            VStack(spacing: 3) {
                ForEach(m.availablePages, id: \.self) { page in
                    if let title = page.group { heading(title, first: page == .overview) }
                    row(page)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 6).padding(.top, min(17, max(9, layout.size.height * 0.02 - 3)))
            .frame(width: panelWidth)
            .background { surface }
            .overlay(alignment: .top) { Hairline() }
            .overlay(alignment: .trailing) {
                if peek == .hover {
                    LinearGradient(colors: [.black.opacity(0.13), .clear], startPoint: .leading, endPoint: .trailing)
                        .frame(width: 18).offset(x: 18).allowsHitTesting(false)
                }
            }
            .contentShape(Rectangle())
            .onHover { inside in
                if inside { peek.enterNavigation(rail: layout.rail, dragging: NSEvent.pressedMouseButtons != 0) }
            }
        }
        .frame(width: max(panelWidth, DashboardLayout.toggleEnd), alignment: .leading)
        .overlay(alignment: .topLeading) {
            Button {
                peek = .closed
                withAnimation(reduceMotion ? nil : .easeOut(duration: 0.18)) { collapsed = !layout.rail }
            } label: {
                Image(systemName: "sidebar.left").font(.system(size: 16))
                    .foregroundStyle(secondaryInk).frame(width: DashboardLayout.toggleSize, height: DashboardLayout.toggleSize)
                    .modifier(ToolFill()).contentShape(Rectangle())
            }
            .buttonStyle(.plain).focused($focus, equals: .toggle).keyboardShortcut("b")
            .help(toggleLabel + "  ⌘B")
            .accessibilityLabel(toggleLabel)
            .offset(x: DashboardLayout.toggleX, y: 9)
        }
        // Moving from a row to the toggle stays inside the same preview.
        .onHover { inside in
            if !inside { peek = .closed }
        }
        .onKeyPress(keys: [.downArrow, .upArrow, .home, .end]) { key in
            let pages = m.availablePages
            guard case .page(let page) = focus, let index = pages.firstIndex(of: page) else { return .ignored }
            switch key.key {
            case .home: focus = .page(.overview)
            case .end: focus = .page(.settings)
            default: focus = .page(pages[(index + (key.key == .upArrow ? -1 : 1) + pages.count) % pages.count])
            }
            return .handled
        }
    }

    private var surface: some View {
        LinearGradient(
            colors: [ink(0x292C33, 0xEEF0F5), ink(0x21232A, 0xE7E9F0), ink(0x1B1D23, 0xE2E5EC)],
            startPoint: .topLeading, endPoint: .bottomTrailing
        ).overlay(alignment: .trailing) { Hairline(vertical: true) }
    }

    private func heading(_ text: String, first: Bool) -> some View {
        ZStack(alignment: .bottomLeading) {
            if labels {
                Text(text).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(secondaryInk)
                    .padding(.leading, 9).padding(.bottom, 6)
            } else if !first {
                Hairline().frame(width: 22).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
            .frame(height: first ? 25 : layout.headingHeight, alignment: .bottomLeading)
    }

    private func row(_ page: Page) -> some View {
        let selected = page == m.page
        let missing = page == .settings && m.missesUsage
        let update = page == .settings && m.updates.status?.pending != nil
        let notices = [missing ? "Usage is missing" : nil, update ? "Update available" : nil]
            .compactMap { $0 }.joined(separator: " · ")
        let shape = RoundedRectangle(cornerRadius: 8)
        let mark = Circle().fill(gold).frame(width: 7, height: 7).accessibilityHidden(true)
        return Button {
            if update { m.openUpdateSettings() }
            else if !selected { m.navigate(page) }
        } label: {
            HStack(spacing: missing && update ? 4 : 7) {
                Image(systemName: page.icon).font(.system(size: 15, weight: .medium))
                    .foregroundStyle(selected ? aqua : ink(0xBDC3D0, 0x555D6C)).frame(width: 18)
                if labels {
                    Text(page.title).font(.system(size: 13, weight: selected ? .semibold : .medium))
                        .foregroundStyle(selected ? aqua : primaryInk).lineLimit(1)
                    Spacer(minLength: 0)
                    if page == .monitor { NeedsBadge(m: m) }
                    if update { updateBadge }
                    if missing { mark }
                    if page == .resources { ResourceAlertBadge(notices: m.resources.notices) }
                }
            }
            .padding(.horizontal, 9)
            .frame(maxWidth: .infinity, minHeight: layout.itemHeight, maxHeight: layout.itemHeight, alignment: .leading)
            .modifier(ToolFill(tint: selected ? .clear : secondaryInk))
            .background {
                if selected {
                    shape.fill(aqua.opacity(scheme == .dark ? 0.14 : 0.11))
                        .overlay(shape.strokeBorder(aqua.opacity(0.10)))
                }
            }
            .overlay(alignment: .topTrailing) {
                if !labels {
                    if page == .monitor { NeedsBadge(m: m).offset(x: 5, y: -2) }
                    if page == .resources { ResourceAlertBadge(notices: m.resources.notices).padding(4) }
                    if update { updateBadge.offset(x: 3, y: -2) }
                    if missing { mark.offset(x: -1, y: update ? layout.itemHeight - 9 : 3) }
                }
            }.contentShape(Rectangle())
        }
        .buttonStyle(.plain).focused($focus, equals: .page(page))
        .accessibilityLabel(page.title).accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityValue(notices)
        .help((notices.isEmpty ? "" : notices + "  ·  ") + page.title + (page == .settings ? "  ⌘," : ""))
    }

    private var updateBadge: some View {
        Text("1").font(.system(size: 11, weight: .semibold)).foregroundStyle(ink(0x58E2CB, 0x005044))
            .frame(width: 17, height: 17).background(labels ? aqua.opacity(0.12) : pane, in: Circle())
            .accessibilityHidden(true)
    }
}
