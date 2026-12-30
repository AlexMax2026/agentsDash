import AppKit

// The logo is always visible. A symbol follows it when monitoring is not simply running.
@MainActor
enum MenuBarIcon {
    private static let logo: NSImage = {
        guard let file = Bundle.main.url(forResource: "MenuBarIcon", withExtension: "svg"),
            let image = NSImage(contentsOf: file)
        else { fatalError("MenuBarIcon.svg is missing from the menu bar app.") }
        return image
    }()

    static func image(symbol: String?, description: String) -> NSImage {
        let parts = [logo] + [symbol.flatMap(mark)].compactMap { $0 }
        let gap: CGFloat = 4
        let width = parts.map(\.size.width).reduce(0, +) + gap * CGFloat(parts.count - 1)
        let image = NSImage(size: NSSize(width: width, height: 18), flipped: false) { bounds in
            var x = bounds.minX
            for part in parts {
                let y = (bounds.height - part.size.height) / 2
                part.draw(in: NSRect(origin: NSPoint(x: x, y: y), size: part.size))
                x += part.size.width + gap
            }
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = description
        return image
    }

    private static func mark(_ symbol: String) -> NSImage? {
        NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 13, weight: .medium))
    }
}
