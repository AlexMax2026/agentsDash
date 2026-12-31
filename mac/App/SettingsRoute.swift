import Foundation

enum SettingsCategory: String {
    case general = "General", island = "Dynamic Island", sources = "Sources & history"
    case computers = "Computers", data = "Data"
}

struct SettingsRoute: Equatable {
    // Choosing the same result again must reopen its disclosure and repeat the highlight.
    let request = UUID()
    let category: SettingsCategory
    let target: String?

    init(_ category: SettingsCategory, _ target: String? = nil) {
        self.category = category
        self.target = target
    }
}

extension AppState {
    func openUpdateSettings() {
        settingsRoute = SettingsRoute(.general, "Software Update")
        if page != .settings { navigate(.settings) }
    }

    var settingsCategories: [SettingsCategory] {
        var items: [SettingsCategory] = [.general]
        if #available(macOS 27.3, *) { items.append(.island) }
        items += [.sources, .computers, .data]
        return items
    }

    var activeSettings: SettingsCategory {
        if let category = settingsRoute?.category, settingsCategories.contains(category) { return category }
        return missesUsage ? .sources : .general
    }
}
