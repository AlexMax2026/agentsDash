import SwiftUI

func ink(_ night: Int, _ day: Int) -> Color {
    Color(
        nsColor: NSColor(name: nil) { mode in
            let n = mode.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? night : day
            return NSColor(
                srgbRed: CGFloat(n >> 16) / 255, green: CGFloat((n >> 8) & 255) / 255, blue: CGFloat(n & 255) / 255,
                alpha: 1)
        })
}

let secondaryInk = ink(0xC2C2CC, 0x505260)
let floatingLabel = ink(0xE0E1EA, 0x414451)
let primaryInk = ink(0xF5F5FA, 0x151722)
let line = ink(0x46444C, 0xCECFD5)
let pane = ink(0x24232B, 0xF1F1F5)
let highlight = ink(0x414047, 0xDFE0E6)
let aqua = ink(0x58E2CB, 0x006856)
let mauve = ink(0xC5A0FF, 0x6334AC)
let peach = ink(0xFFAC76, 0x92400C)
let gold = ink(0xFFD066, 0x7A5200)
let sky = ink(0x8FB9FF, 0x325F9D)
let danger = ink(0xFF989B, 0xA41D31)
// Fill behind white text.
let attention = ink(0xD62839, 0xC8242F)

// Colors identify families. The strength of an accent is a design convention,
// never a benchmark result. Keep full model IDs for all metrics and filters.
enum SeriesTone: String, CaseIterable, Decodable, Sendable {
    case haiku, sonnet, opus, fable, mythos
    case luna, codex, gpt, sol, astra
    case flashLite, flash, pro, ultra
    case olive, lemon, orchid, slate, neutral

    // Charts stack and list the models in the order above.
    private static let places = Dictionary(uniqueKeysWithValues: allCases.enumerated().map { ($1, $0) })
    private var place: Int { Self.places[self]! }

    static func inFamilyOrder(_ a: (tone: Self?, name: String), _ b: (tone: Self?, name: String)) -> Bool {
        if a.tone != b.tone { return (a.tone?.place ?? -1) < (b.tone?.place ?? -1) }
        return a.name.localizedStandardCompare(b.name) == .orderedAscending
    }

    static func app(_ name: String) -> Self {
        switch name {
        case "Claude Code": .opus
        case "Codex": .codex
        case "agy": .flash
        default: .neutral
        }
    }

    static func model(_ id: String) -> Self { Self(rawValue: ModelRule.of(id).tone)! }

    // The name for every version that shares a hue. IDs without a tier word use the family name.
    static func tier(_ id: String) -> String { ModelRule.of(id).tier.known }

    // Dark and light accents, then six increasing OKLCH lightness levels.
    // Light mode reverses the ramp. Only the measured total chooses the level.
    var swatches: (night: Int, day: Int, heat: [Int]) {
        switch self {
        case .haiku: (0xEFD098, 0x81581D, [0x4B3E24, 0x73613B, 0x9F8653, 0xC3A467, 0xE6C27B, 0xF3DFB9])
        case .sonnet: (0xFFB458, 0x995000, [0x593710, 0x88561E, 0xBB782C, 0xE59439, 0xF8B97B, 0xFBDBBD])
        case .opus: (0xFF8549, 0xBB420C, [0x6D2600, 0xA53E00, 0xE05700, 0xFF7E45, 0xFFB293, 0xFFD8C8])
        case .fable: (0xFF6571, 0xBC243D, [0x7B0020, 0xBA0035, 0xF13654, 0xFF7881, 0xFFAFB0, 0xFFD6D6])
        case .mythos: (0xFF4599, 0xBB1266, [0x760044, 0xB30069, 0xE63890, 0xFF6EAF, 0xFFAACB, 0xFFD4E3])
        case .luna: (0xA6D9AF, 0x356745, [0x294830, 0x426F4C, 0x5D996A, 0x73BC83, 0x8BDE9D, 0xB8F2C3])
        case .codex: (0x65E9A8, 0x007248, [0x134C2D, 0x237548, 0x33A064, 0x41C57C, 0x4EE893, 0x96FBBB])
        case .gpt: (0x91C9D4, 0x36606B, [0x2B4546, 0x466B6C, 0x619395, 0x79B5B7, 0x8FD6D8, 0xB1EFF0])
        case .sol: (0x23E6CC, 0x007263, [0x004B40, 0x007463, 0x00A089, 0x00C4A9, 0x00E7C7, 0x65FFE1])
        case .astra: (0x1EC9FF, 0x0063A3, [0x004661, 0x006C94, 0x0095CA, 0x00B7F8, 0x80D3FF, 0xC0E8FF])
        case .flashLite: (0xACBFDF, 0x516388, [0x2A4259, 0x436788, 0x5F8EBA, 0x84ADD5, 0xB1CBE4, 0xD6E3F0])
        case .flash: (0x82B3FF, 0x2F61B8, [0x113D7E, 0x1F5FBE, 0x4587ED, 0x7BAAF2, 0xACC9F6, 0xD3E2FA])
        case .pro: (0x9380FF, 0x5633BF, [0x480B9E, 0x6A3CCF, 0x8E69FA, 0xAA97FC, 0xC7BEFD, 0xE1DDFE])
        case .ultra: (0xC451FF, 0x8615C1, [0x5D0087, 0x8927BE, 0xB156EA, 0xCC82FF, 0xDEB3FF, 0xEDD7FF])
        case .olive: (0xBED888, 0x576714, [0x374619, 0x576C2C, 0x79953F, 0x95B74F, 0xB0D95E, 0xC8F472])
        case .lemon: (0xE6DD70, 0x6F5E18, [0x454112, 0x6B6621, 0x938D31, 0xB5AD3E, 0xD6CC4A, 0xF2E755])
        case .orchid: (0xE6A3E8, 0x8C3990, [0x5B285E, 0x89438D, 0xB26AB6, 0xD489D8, 0xE8B2EA, 0xF3D7F4])
        case .slate: (0xAEB8D3, 0x535F84, [0x303B6E, 0x525F95, 0x7886BA, 0x9CA7CC, 0xBFC7DE, 0xDDE1ED])
        case .neutral: (0xC2C2CC, 0x505260, [0x3C3F49, 0x5F636E, 0x858993, 0xA6A8B0, 0xC5C7CC, 0xE0E1E4])
        }
    }

    // A cell without any amount.
    static let empty = ink(0x2F2E36, 0xE5E4EB)
    private static let scales: [(accent: Color, heat: [Color])] = allCases.map { tone in
        let values = tone.swatches
        let heat = zip(values.heat, values.heat.reversed()).map { ink($0.0, $0.1) }
        return (ink(values.night, values.day), [empty] + heat)
    }

    var color: Color { Self.scales[place].accent }
    // Seven shades, from no amount to the most.
    var shades: [Color] { Self.scales[place].heat }
    func heat(_ band: Int) -> Color { shades[band] }
}

struct LegendEntry: Identifiable {
    let name: String
    let label: SeriesLabel
    let color: Color
    let value: String
    let amount: Double
    let tone: SeriesTone?
    var id: String { name }

    // Rank by the total shown beside each name, for the selected range. Family order only breaks ties.
    static func sections(_ entries: [Self]) -> (visible: [Self], extra: [Self]) {
        guard entries.first?.tone != nil else { return (entries, []) }
        let ranked = entries.sorted {
            $0.amount == $1.amount
                ? SeriesTone.inFamilyOrder(($0.tone, $0.name), ($1.tone, $1.name)) : $0.amount > $1.amount
        }
        return (Array(ranked.prefix(4)), Array(ranked.dropFirst(4)))
    }
}
