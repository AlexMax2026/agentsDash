import SwiftUI

struct SettingsMatch: Identifiable {
    let category: SettingsCategory?
    let title: String
    let keywords: String
    var id: String { title }

    init(_ category: SettingsCategory?, _ title: String, _ keywords: String) {
        self.category = category
        self.title = title
        self.keywords = keywords
    }

    var isCategory: Bool { category?.rawValue == title }

    func destination() -> SettingsRoute? {
        category.map { SettingsRoute($0, isCategory ? nil : title) }
    }

    static func search(
        _ query: String, categories: [SettingsCategory], agents: [String]
    ) -> [Self] {
        let phrase = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let tokens = phrase.split(whereSeparator: \.isWhitespace)
        guard !tokens.isEmpty else { return [] }
        func matches(_ text: String) -> Bool {
            tokens.allSatisfy { text.localizedCaseInsensitiveContains(String($0)) }
        }
        func rank(_ match: Self) -> Int {
            if match.title.lowercased().hasPrefix(phrase) { return 0 }
            return matches(match.title) ? 1 : 2
        }
        var entries: [Self] = [
            .init(.general, "Appearance", "light dark theme"),
            .init(.general, "Refresh interval", "automatic update 1s 2s 3s 5s 10s"),
            .init(.general, "Event fields", "inspector summary json"),
            .init(.general, "Reset view", "saved views filters time ranges"),
            .init(.general, "Start at login", "startup launch sign in background menu bar"),
            .init(.general, "Software Update", "version check now download"),
            .init(.general, "Check for updates daily", "automatic version release"),
            .init(.general, "System metrics", "cpu gpu memory network monitoring temperature total power"),
            .init(.general, "Power per agent", "watts helper permission approval"),
            .init(.island, "Show Dynamic Island", "live activities camera"),
            .init(.island, "Island content", "agents live 24h system cpu temperature"),
            .init(.island, "Expand on alerts", "agent needs you approval stalled open when needed"),
        ]
        entries += agents.map { SettingsMatch(.sources, $0, "logs source files sessions tokens missing usage scan") }
        entries += [
            .init(.sources, "History calibration", "calibrate check files"),
            .init(.sources, "Local data folder", "storage index path monitoring"),
            .init(.computers, "Add a computer", "pairing code hostname contact history remove sync tailscale windows"),
            .init(.computers, "What you share", "live steps prompts replies"),
            .init(.data, "Daily backup", "history location folder restore go back take over"),
        ]
        let visible = categories.flatMap { category in
            [Self(category, category.rawValue, "")] + entries.filter { $0.category == category }
        }
        var results = visible.filter { item in
            matches([item.title, item.keywords, item.category?.rawValue ?? ""].joined(separator: " "))
        }.sorted { rank($0) < rank($1) }
        if matches("capture approvals recording gateway rules retention dev storage") {
            results.append(.init(nil, "Capture & approvals", ""))
        }
        return results
    }
}

enum SettingsSourceStatus: Equatable {
    case clear, warning, progress(Int?)

    @MainActor static func read(_ m: AppState) -> Self {
        let check = m.calibration ?? m.host.state?.calibration
        if let check, check.running { return .progress(check.found > 0 ? check.percent : nil) }
        if m.calibrationDue || m.missesUsage || check?.phase == .interrupted || (check?.failures ?? 0) > 0 {
            return .warning
        }
        return m.sources.contains {
            $0.failures > 0 || $0.skipped > 0 || $0.vaultGaps > 0 || ($0.compared?.missing ?? 0) > 0
        } ? .warning : .clear
    }

    var label: String {
        switch self {
        case .clear: ""
        case .warning: "Check sources"
        case .progress(let percent): percent.map { "Calibrating history, \($0)%" } ?? "Calibrating history"
        }
    }
}

struct SettingsActions: View {
    @ObservedObject var m: AppState
    @Environment(\.dashboardWidth) private var width
    @State private var query = ""
    @State private var index: Int?
    @FocusState private var focused: Bool
    @FocusState private var focusedCategory: SettingsCategory?
    @Environment(\.colorScheme) private var scheme

    private var matches: [SettingsMatch] {
        SettingsMatch.search(query, categories: m.settingsCategories, agents: m.sources.map { $0.name(among: m.sources) })
    }

    var body: some View {
        HStack(spacing: width < 1050 ? 6 : 9) {
            categories
            Spacer(minLength: 0)
            Button { m.showCapture() } label: {
                HStack(spacing: 6) {
                    Image(systemName: "shield")
                    if width >= 1160 {
                        Text("Capture & approvals")
                        Image(systemName: "arrow.up.right").font(.system(size: 11))
                    }
                }.toolLabel(secondaryInk)
            }.buttonStyle(.plain).help("Capture & approvals").accessibilityLabel("Capture & approvals")
            field
        }
    }

    static func move(
        _ key: KeyEquivalent, modifiers: EventModifiers, from current: SettingsCategory, in items: [SettingsCategory]
    ) -> SettingsCategory? {
        guard modifiers.intersection([.command, .control, .option, .shift]).isEmpty,
              let index = items.firstIndex(of: current) else { return nil }
        switch key {
        case .home: return items.first
        case .end: return items.last
        case .leftArrow: return items[(index + items.count - 1) % items.count]
        case .rightArrow: return items[(index + 1) % items.count]
        default: return nil
        }
    }

    private func select(_ category: SettingsCategory) {
        close()
        m.settingsRoute = SettingsRoute(category)
    }

    private var categories: some View {
        let items = m.settingsCategories
        let status = SettingsSourceStatus.read(m)
        return HStack(spacing: 1) {
            ForEach(items, id: \.self) { category in
                let selected = category == m.activeSettings
                let source = category == .sources && status != .clear
                Button { select(category) } label: {
                    HStack(spacing: 6) {
                        ViewThatFits(in: .horizontal) {
                            Text(category.rawValue).fixedSize()
                            if source { Text("Sources").fixedSize() }
                        }
                        if source { indicator(status) }
                    }
                    .font(.system(size: 12, weight: selected ? .semibold : .medium))
                    .foregroundStyle(selected ? primaryInk : secondaryInk)
                    .padding(.horizontal, width < 1050 ? 8 : width < 1110 ? 9 : 12).frame(height: 22)
                    .background {
                        if selected {
                            RoundedRectangle(cornerRadius: 6).fill(scheme == .light ? Color.white : highlight)
                                .overlay(RoundedRectangle(cornerRadius: 6).stroke(line))
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain).focused($focusedCategory, equals: category)
                .accessibilityLabel(category.rawValue).accessibilityValue(source ? status.label : "")
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .padding(3).background(secondaryInk.opacity(0.10), in: RoundedRectangle(cornerRadius: 9))
        .onKeyPress(keys: [.leftArrow, .rightArrow, .home, .end]) { event in
            guard let current = focusedCategory,
                  let next = Self.move(event.key, modifiers: event.modifiers, from: current, in: items)
            else { return .ignored }
            select(next)
            focusedCategory = next
            return .handled
        }
    }

    @ViewBuilder private func indicator(_ status: SettingsSourceStatus) -> some View {
        switch status {
        case .clear: EmptyView()
        case .warning:
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(gold).help(status.label)
        case .progress(let percent):
            Text(percent.map { "\($0)%" } ?? "…").monospacedDigit().fixedSize().foregroundStyle(aqua).help(status.label)
        }
    }

    private var field: some View {
        HStack(spacing: 7) {
            Button { focused = true } label: { Image(systemName: "magnifyingglass") }
                .keyboardShortcut("k").accessibilityLabel("Search settings")
            TextField("Search settings", text: $query).textFieldStyle(.plain).focused($focused)
                .foregroundStyle(primaryInk)
                .onChange(of: query) { index = nil }
                .onSubmit {
                    let list = matches, item = index ?? 0
                    if list.indices.contains(item) { show(list[item]) }
                }
                .onExitCommand { close() }
                .onKeyPress(keys: [.upArrow, .downArrow]) { event in
                    let count = matches.count
                    guard count > 0 else { return .ignored }
                    index = event.key == .downArrow ? ((index ?? -1) + 1) % count : ((index ?? 0) + count - 1) % count
                    return .handled
                }
            if !query.isEmpty {
                Button { query = ""; focused = true } label: { Image(systemName: "xmark.circle.fill") }
                    .accessibilityLabel("Clear search")
            }
        }
        .font(.system(size: 12.5)).buttonStyle(.plain).foregroundStyle(secondaryInk)
        .padding(.horizontal, 10).frame(minWidth: 134, maxWidth: width < 1160 ? 198 : 218, minHeight: 28)
        .background(secondaryInk.opacity(0.09), in: RoundedRectangle(cornerRadius: 8))
        .overlay {
            GeometryReader { field in
                if query.isEmpty && field.size.width >= 187 {
                    Text("⌘K").fixedSize().padding(.trailing, 10)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
                        .font(.system(size: 12, weight: .medium)).foregroundStyle(secondaryInk)
                }
            }.allowsHitTesting(false).accessibilityHidden(true)
        }
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(focused ? aqua : line))
        .overlay(alignment: .topTrailing) {
            if focused && !query.trimmingCharacters(in: .whitespaces).isEmpty { results.offset(y: 42) }
        }
    }

    private var results: some View {
        let items = matches
        return ScrollViewReader { reader in
            ScrollView {
                VStack(spacing: 0) {
                    if items.isEmpty { Text("No matching settings").hintLabel().frame(height: 42) }
                    ForEach(Array(items.enumerated()), id: \.element.id) { i, match in
                        Button { show(match) } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(match.title)
                                if !match.isCategory { Text(match.category?.rawValue ?? "Network").hintLabel() }
                            }.padding(.horizontal, 9).frame(maxWidth: .infinity, minHeight: 42, alignment: .leading)
                                .background(i == index ? aqua.opacity(0.12) : .clear, in: RoundedRectangle(cornerRadius: 7))
                                .contentShape(Rectangle())
                        }.buttonStyle(.plain).id(i).onHover { if $0 { index = i } }
                    }
                }
            }.frame(height: min(420, CGFloat(max(1, items.count)) * 42))
                .onChange(of: index) { if let index { reader.scrollTo(index) } }
        }
        .padding(6).frame(width: 300)
        .background(pane, in: RoundedRectangle(cornerRadius: 11))
        .overlay(RoundedRectangle(cornerRadius: 11).stroke(line, lineWidth: 0.7))
        .shadow(color: .black.opacity(0.22), radius: 12, y: 6)
    }

    private func show(_ match: SettingsMatch) {
        close()
        if let request = match.destination() { m.settingsRoute = request }
        else { m.showCapture() }
    }

    private func close() {
        query = ""
        focused = false
    }
}
