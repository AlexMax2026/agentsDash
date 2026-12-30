// The maker or product line behind a model ID. Families decide marks, counts and the hues of charts.
enum ModelFamily: String, CaseIterable, Decodable, Sendable {
    case claude = "Claude", gemini = "Gemini", gpt = "GPT"
    case deepSeek = "DeepSeek", qwen = "Qwen", kimi = "Kimi", glm = "GLM", miniMax = "MiniMax"
    case grok = "Grok", mistral = "Mistral", llama = "Llama"

    init?(model id: String) {
        guard let family = ModelRule.of(id).family else { return nil }
        self = family
    }

    static func shortName(_ id: String) -> String { ModelRule.of(id).short }
}

// What a model ID tells about its model, by the rules in src/activity/model.rs.
struct ModelRule: Decodable, Sendable {
    let family: ModelFamily?
    // Opus 5.5 and Opus.
    let short, tier: String
    // A name of SeriesTone.
    let tone: String

    static let of = Rule<Self> { agentsdash_model($0) }
}
