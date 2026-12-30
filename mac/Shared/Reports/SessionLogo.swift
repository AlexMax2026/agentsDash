import SwiftUI

enum SessionLogo: String, CaseIterable {
    case codex = "codex-color"
    case claudeCode = "claudecode-color"
    case claude = "claude-color"
    case antigravity = "antigravity-color"
    case deepSeek = "deepseek-color"
    case gemini = "gemini-color"
    case geminiCLI = "geminicli-color"
    case cursor, githubcopilot, opencode, windsurf
    case openAI = "openai"
    case qwen, moonshot, zhipu, minimax, mistral

    init?(app: String) {
        switch app.lowercased() {
        case "codex", "openai codex", "codex cli": self = .codex
        case "claude code", "claudecode": self = .claudeCode
        case "claude": self = .claude
        case "agy", "antigravity", "antigravity cli", "google antigravity": self = .antigravity
        case "deepseek": self = .deepSeek
        case "gemini": self = .gemini
        case "gemini cli": self = .geminiCLI
        case "cursor", "cursor agent": self = .cursor
        case "github copilot", "github copilot cli": self = .githubcopilot
        case "opencode": self = .opencode
        case "windsurf": self = .windsurf
        default: return nil
        }
    }

    // The marks for these apps are solid tiles once tinted, so use the maker's outline.
    var silhouette: Self {
        switch self {
        case .codex: .openAI
        case .geminiCLI: .gemini
        default: self
        }
    }

    @MainActor
    static let images: [SessionLogo: NSImage] = {
        var images = [SessionLogo: NSImage]()
        for logo in allCases {
            if let file = Bundle.main.url(forResource: logo.rawValue, withExtension: "png", subdirectory: "SessionLogos") {
                images[logo] = NSImage(contentsOf: file)
            }
        }
        return images
    }()
}

extension ModelFamily {
    var logo: SessionLogo? {
        switch self {
        case .claude: .claude
        case .gemini: .gemini
        case .gpt: .openAI
        case .deepSeek: .deepSeek
        case .qwen: .qwen
        case .kimi: .moonshot
        case .glm: .zhipu
        case .miniMax: .minimax
        case .mistral: .mistral
        case .grok, .llama: nil
        }
    }
}

// What a chart shows for a group. The full name stays the identity for data, filters and exports.
struct SeriesLabel {
    let text: String
    let logo: SessionLogo?
}

extension SeriesLabel {
    init(_ name: String, byApp: Bool) {
        if byApp {
            self.init(text: agentName(name).known, logo: SessionLogo(app: name)?.silhouette)
        } else {
            self.init(text: ModelFamily.shortName(name).known, logo: ModelFamily(model: name)?.logo)
        }
    }
}

struct SessionIcon: View {
    let app: String
    var size: CGFloat = 24

    var body: some View {
        Group {
            if let logo = SessionLogo(app: app), let image = SessionLogo.images[logo] {
                Image(nsImage: image)
                    .renderingMode(logo.rawValue.hasSuffix("-color") ? .original : .template)
                    .resizable().scaledToFit().foregroundStyle(primaryInk)
            } else {
                Image(systemName: "app.dashed").foregroundStyle(secondaryInk)
            }
        }.frame(width: size, height: size).accessibilityHidden(true)
    }
}

// The mark takes the series color, so one glyph shows the maker and matches the chart.
struct SeriesMark: View {
    let label: SeriesLabel
    let color: Color

    var body: some View {
        Group {
            if let logo = label.logo, let image = SessionLogo.images[logo] {
                Image(nsImage: image).renderingMode(.template).resizable().interpolation(.high).scaledToFit()
                    .foregroundStyle(color)
            } else {
                Circle().fill(color).frame(width: 8, height: 8)
            }
        }.frame(width: 13, height: 13).accessibilityHidden(true)
    }
}

// A model in a list. Views that compare exact IDs show the ID itself.
struct ModelName: View {
    let id: String

    var body: some View {
        let label = SeriesLabel(id, byApp: false)
        HStack(spacing: 6) {
            SeriesMark(label: label, color: SeriesTone.model(id).color)
            Text(label.text).lineLimit(1).truncationMode(.middle)
        }.help(id.known)
    }
}
