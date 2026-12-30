//! What a model ID tells about its model: the maker, the tier, a short name and the hue in charts.
//! These are for reading only. Filters, sums and stored values keep the full ID.
use crate::infra::natural;
use serde::Serialize;
use std::{borrow::Cow, cmp::Ordering};

/// The maker or product line. An earlier one is the publisher of a distilled model that names two,
/// such as DeepSeek over Qwen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Family {
    Claude,
    Gemini,
    #[serde(rename = "GPT")]
    Gpt,
    DeepSeek,
    Qwen,
    Kimi,
    #[serde(rename = "GLM")]
    Glm,
    MiniMax,
    Grok,
    Mistral,
    Llama,
}

/// One hue for every version of a tier. Charts stack and list the models in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Haiku,
    Sonnet,
    Opus,
    Fable,
    Mythos,
    Luna,
    Codex,
    Gpt,
    Sol,
    Astra,
    FlashLite,
    Flash,
    Pro,
    Ultra,
    Olive,
    Lemon,
    Orchid,
    Slate,
    Neutral,
}

#[derive(Debug, Serialize)]
pub struct Model {
    pub family: Option<Family>,
    /// claude-opus-5-5 becomes Opus 5.5.
    pub short: String,
    /// The name of all versions with this hue. IDs without a tier word have the one of the family.
    pub tier: String,
    pub tone: Tone,
    /// The hue of the maker, for charts that combine its models. None without a family.
    #[serde(skip)]
    pub maker: Option<Tone>,
}

impl Model {
    pub fn of(id: &str) -> Self {
        let words = words(id);
        let family = Family::of(id, &words);
        let tone = tone(family, &words);
        Self {
            family,
            short: family.map_or_else(|| id.to_owned(), |family| short(id, family)),
            tier: family.map_or_else(|| id.to_owned(), |family| tier(family, tone, &words)),
            tone,
            maker: family.map(Family::tone),
        }
    }
}

/// One color of a chart: an app, a tier such as Opus, or a maker such as Claude. The empty name is for
/// what the logs name no model or app for. Series are in the order of their hues, then of their names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Series {
    pub name: String,
    pub tone: Tone,
    pub family: Option<Family>,
}

impl Series {
    pub fn app(label: &str) -> Self {
        let tone = match label {
            "Claude Code" => Tone::Opus,
            "Codex" => Tone::Codex,
            "agy" => Tone::Flash,
            _ => Tone::Neutral,
        };
        Self {
            name: label.to_owned(),
            tone,
            family: None,
        }
    }

    /// Versions of a tier share a hue, so they share a series. Unknown models keep their own.
    pub fn tier(id: &str) -> Self {
        let model = Model::of(id);
        Self {
            name: model.tier,
            tone: model.tone,
            family: model.family,
        }
    }

    pub fn maker(id: &str) -> Self {
        let model = Model::of(id);
        Self {
            name: model
                .family
                .map_or_else(|| id.to_owned(), |family| family.name().to_owned()),
            tone: model.maker.unwrap_or(model.tone),
            family: model.family,
        }
    }
}

impl Ord for Series {
    fn cmp(&self, other: &Self) -> Ordering {
        self.tone
            .cmp(&other.tone)
            .then_with(|| natural::compare(&self.name, &other.name))
    }
}
impl PartialOrd for Series {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Family {
    const ALL: [Self; 11] = [
        Self::Claude,
        Self::Gemini,
        Self::Gpt,
        Self::DeepSeek,
        Self::Qwen,
        Self::Kimi,
        Self::Glm,
        Self::MiniMax,
        Self::Grok,
        Self::Mistral,
        Self::Llama,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
            Self::Gpt => "GPT",
            Self::DeepSeek => "DeepSeek",
            Self::Qwen => "Qwen",
            Self::Kimi => "Kimi",
            Self::Glm => "GLM",
            Self::MiniMax => "MiniMax",
            Self::Grok => "Grok",
            Self::Mistral => "Mistral",
            Self::Llama => "Llama",
        }
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &[
                "claude",
                "anthropic",
                "haiku",
                "sonnet",
                "opus",
                "fable",
                "mythos",
            ],
            Self::Gemini => &["google", "gemini", "gemma"],
            Self::Gpt => &[
                "gpt", "chatgpt", "openai", "codex", "luna", "terra", "sol", "astra",
            ],
            Self::DeepSeek => &["deepseek"],
            Self::Qwen => &["qwen", "qwq", "qvq"],
            Self::Kimi => &["kimi", "moonshot", "moonshotai"],
            Self::Glm => &["glm", "chatglm", "zhipu", "zhipuai"],
            Self::MiniMax => &["minimax", "minimaxai"],
            Self::Grok => &["grok", "xai"],
            Self::Mistral => &[
                "mistral",
                "mistralai",
                "ministral",
                "mixtral",
                "codestral",
                "devstral",
                "magistral",
                "pixtral",
            ],
            Self::Llama => &["llama", "codellama"],
        }
    }

    /// Tier keywords in precedence order; the first match in an ID wins.
    fn tiers(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Claude => &[
                ("haiku", "Haiku"),
                ("sonnet", "Sonnet"),
                ("opus", "Opus"),
                ("fable", "Fable"),
                ("mythos", "Mythos"),
            ],
            Self::Gpt => &[
                ("luna", "Luna"),
                ("codex", "Codex"),
                ("sol", "Sol"),
                ("astra", "Astra"),
            ],
            Self::Gemini => &[("ultra", "Ultra"), ("pro", "Pro"), ("flash", "Flash")],
            _ => &[],
        }
    }

    fn of(id: &str, words: &[String]) -> Option<Self> {
        let named = |family: &Self| {
            let keywords = family.keywords();
            words.iter().any(|word| keywords.contains(&word.as_str()))
        };
        let family = Self::ALL.into_iter().find(named);
        family.or_else(|| {
            parts(id)
                .into_iter()
                .any(is_reasoning_series)
                .then_some(Self::Gpt)
        })
    }

    fn tone(self) -> Tone {
        match self {
            Self::Claude => Tone::Opus,
            Self::Gpt => Tone::Sol,
            Self::Gemini => Tone::Flash,
            // Other families share four hues. Their marks and names tell them apart.
            Self::Qwen | Self::MiniMax => Tone::Orchid,
            Self::Glm | Self::Llama => Tone::Olive,
            Self::Kimi | Self::Mistral => Tone::Lemon,
            Self::DeepSeek | Self::Grok => Tone::Slate,
        }
    }
}

fn words(id: &str) -> Vec<String> {
    let id = id.to_lowercase();
    let words = id.split(|c: char| !c.is_alphabetic());
    words
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn tone(family: Option<Family>, words: &[String]) -> Tone {
    let has = |word: &str| words.iter().any(|other| other == word);
    let first = |tones: &[(&str, Tone)], rest: Tone| {
        let found = tones.iter().find(|(word, _)| has(word));
        found.map_or(rest, |&(_, tone)| tone)
    };
    match family {
        Some(Family::Claude) => first(
            &[
                ("haiku", Tone::Haiku),
                ("opus", Tone::Opus),
                ("fable", Tone::Fable),
                ("mythos", Tone::Mythos),
            ],
            Tone::Sonnet,
        ),
        Some(Family::Gemini) => first(
            &[
                ("ultra", Tone::Ultra),
                ("pro", Tone::Pro),
                ("lite", Tone::FlashLite),
                ("nano", Tone::FlashLite),
            ],
            Tone::Flash,
        ),
        Some(Family::Gpt) => first(
            &[
                ("astra", Tone::Astra),
                ("sol", Tone::Sol),
                ("luna", Tone::Luna),
                ("codex", Tone::Codex),
                ("mini", Tone::Luna),
                ("nano", Tone::Luna),
            ],
            Tone::Gpt,
        ),
        Some(family) => family.tone(),
        None if words.is_empty() => Tone::Neutral,
        None => {
            let name = words.join("-");
            let hash = name
                .bytes()
                .fold(0u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into()));
            [Tone::Olive, Tone::Lemon, Tone::Orchid, Tone::Slate][hash as usize % 4]
        }
    }
}

fn tier(family: Family, tone: Tone, words: &[String]) -> String {
    let mut tiers = family.tiers().iter();
    let found = tiers.find(|(word, _)| words.iter().any(|other| other == word));
    let name = found.map_or(family.name(), |&(_, name)| name);
    match tone {
        Tone::FlashLite => format!("{name} Lite"),
        Tone::Luna if name == family.name() => format!("{name} Mini"),
        _ => name.to_owned(),
    }
}

/// Only the family word and the route before the ID are dropped, so two different versions never
/// share a name.
fn short(id: &str, family: Family) -> String {
    let mut parts: Vec<Cow<str>> = parts(id).into_iter().map(Cow::Borrowed).collect();
    if parts.is_empty() {
        return id.to_owned();
    }
    let version = parts.iter().position(|part| is_version(part));
    if let Some(at) = version
        && let Some(minor) = parts.get(at + 1)
        // Claude IDs write 5.5 as 5-5.
        && is_version(minor)
        && !parts[at].contains('.')
        && !minor.contains('.')
    {
        parts[at] = format!("{}.{minor}", parts[at]).into();
        parts.remove(at + 1);
    }
    let brand = family.name().to_lowercase();
    let is_tier = |part: &str| {
        let word = part.to_lowercase();
        match family {
            Family::Claude | Family::Gemini => {
                word != brand && word.chars().all(char::is_alphabetic)
            }
            Family::Gpt => ["codex", "luna", "terra", "sol", "astra"].contains(&word.as_str()),
            _ => false,
        }
    };
    let tier = parts.iter().position(|part| is_tier(part));
    let (Some(version), Some(tier)) = (version, tier) else {
        return join(&parts);
    };
    let mut name = capitalized(&parts[tier].to_lowercase());
    name.push(' ');
    name.push_str(&parts[version]);
    let rest = parts
        .iter()
        .enumerate()
        .filter(|&(at, part)| at != version && at != tier && part.to_lowercase() != brand);
    let rest: Vec<_> = rest.map(|(_, part)| part.clone()).collect();
    if !rest.is_empty() {
        name.push(' ');
        name.push_str(&join(&rest));
    }
    name
}

/// Drops routes such as openai/ and us.anthropic. while keeping version dots.
fn parts(id: &str) -> Vec<&str> {
    let mut routes = id.split('/').filter(|part| !part.is_empty());
    let mut name = routes.next_back().unwrap_or_default();
    while let Some((route, rest)) = name.split_once('.')
        && route.chars().all(char::is_alphabetic)
        && rest.starts_with(char::is_alphabetic)
    {
        name = rest;
    }
    let parts = name.split(['-', '_', '@', ' ']);
    parts.filter(|part| !part.is_empty()).collect()
}

fn is_version(part: &str) -> bool {
    part.split('.')
        .all(|number| (1..=2).contains(&number.chars().count()) && is_number(number))
}

fn is_number(part: &str) -> bool {
    part.chars().all(char::is_numeric)
}

/// OpenAI's o4 and the like.
fn is_reasoning_series(part: &str) -> bool {
    let mut letters = part.chars();
    matches!(letters.next(), Some('o' | 'O'))
        && letters.next().is_some_and(char::is_numeric)
        && letters.next().is_none()
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters.as_str().chars()).collect()
}

fn styled(part: &str) -> String {
    match part.to_lowercase().as_str() {
        "gpt" => "GPT".into(),
        "chatgpt" => "ChatGPT".into(),
        "oss" => "OSS".into(),
        "deepseek" => "DeepSeek".into(),
        "qwq" => "QwQ".into(),
        "qvq" => "QvQ".into(),
        "glm" => "GLM".into(),
        "chatglm" => "ChatGLM".into(),
        "minimax" => "MiniMax".into(),
        _ if is_reasoning_series(part) => part.into(),
        _ => capitalized(part),
    }
}

/// Keeps the hyphens inside a release date such as 2025-08-07.
fn join(parts: &[Cow<str>]) -> String {
    let mut text = String::new();
    let mut after_number = false;
    for part in parts {
        let number = is_number(part);
        if !text.is_empty() {
            let dated = after_number && number && part.chars().count() == 2;
            text.push(if dated { '-' } else { ' ' });
        }
        text.push_str(&styled(part));
        after_number = number;
    }
    text
}
