use super::{client::Client, *};
pub(super) const VERSION: &str = "isolated-1";
pub(super) const SCORER: &str = "distribution-2";

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Config {
    pub entry: String,
    pub provider: String,
    pub origin: String,
    pub protocol: String,
    pub model: String,
    pub client: String,
    pub context: String,
    pub tools: String,
    pub temperature: Option<f64>,
    // Absent for a direct connection, so that saved configurations keep their identity.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub effort: String,
    pub tier: String,
    pub repeats: u32,
    pub image: bool,
    pub requests: u32,
    pub tokens: u64,
    pub timeout: u32,
    pub usd: Option<f64>,
    pub input_price: Option<f64>,
    pub output_price: Option<f64>,
    pub interval: u32,
    pub rounds: u32,
    pub details: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            entry: "Direct API".into(),
            provider: "".into(),
            origin: "".into(),
            protocol: "Chat".into(),
            model: "".into(),
            client: env!("CARGO_PKG_VERSION").into(),
            context: "Fixed".into(),
            tools: "None".into(),
            temperature: None,
            effort: "".into(),
            tier: "Quick".into(),
            repeats: 25,
            image: false,
            requests: 4,
            tokens: 12000,
            timeout: 60,
            usd: None,
            input_price: None,
            output_price: None,
            interval: 0,
            rounds: 1,
            details: false,
        }
    }
}
#[derive(Serialize)]
pub(super) struct Probe {
    pub id: String,
    pub prompt: String,
    pub limit: u32,
    pub image: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(skip)]
    pub expected: &'static str,
}
impl Probe {
    fn reserve(&self) -> u64 {
        self.prompt.len() as u64 + 128 + if self.image { 2048 } else { 0 }
    }
}
pub(super) fn safe(s: &str) -> bool {
    (1..=140).contains(&s.len())
        && s.chars()
            .all(|c| c.is_alphanumeric() || " .-_:/".contains(c))
        && !s.contains("..")
        && !s.contains("://")
        && !s.starts_with("sk-")
}
pub(super) fn model_id(s: &str) -> bool {
    safe(s)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:/".contains(&b))
        && s.split('/').all(|part| !part.is_empty() && part != ".")
}
impl Config {
    pub fn signed_in(&self) -> Option<Client> {
        Client::from_entry(&self.entry)
    }
    pub fn is_public(&self) -> bool {
        self.tier == "Dubias"
    }
    pub fn version(&self) -> &'static str {
        if self.is_public() {
            dubias::VERSION
        } else {
            VERSION
        }
    }
    pub fn scorer(&self) -> &'static str {
        if self.is_public() {
            dubias::SCORER
        } else {
            SCORER
        }
    }
    pub fn validate(&self, offline: bool) -> Result<()> {
        for (name, value) in [
            ("provider name", &self.provider),
            ("model ID", &self.model),
            ("client version", &self.client),
            ("tool label", &self.tools),
            ("context label", &self.context),
        ] {
            ensure!(!value.trim().is_empty(), "Enter a {name}.");
            ensure!(
                safe(value),
                "Check the {name}. Use a short label without credentials or URLs."
            );
        }
        ensure!(
            matches!(
                self.entry.as_str(),
                "Direct API" | "Codex CLI" | "Codex desktop" | "Claude Code" | "agy"
            ),
            "Unknown entry."
        );
        ensure!(
            matches!(
                self.protocol.as_str(),
                "Chat" | "Responses" | "Messages" | "Gemini"
            ),
            "Choose a supported API protocol."
        );
        let client = self.signed_in();
        if !offline {
            ensure!(
                client.is_some()
                    || (self.entry == "Direct API"
                        && self.client == env!("CARGO_PKG_VERSION")
                        && self.effort.is_empty()),
                "This client cannot guarantee isolation. Import a controlled run instead."
            );
            ensure!(
                self.context == "Fixed" && self.tools == "None",
                "Live runs use the fixed context without tools."
            );
        }
        if !offline && client.is_some() {
            ensure!(
                matches!(self.tier.as_str(), "Dubias" | "Quick"),
                "{} adds its own prompt tokens. Use Dubias or Quick, or a direct API connection.",
                self.entry
            );
            ensure!(
                matches!(
                    self.effort.as_str(),
                    "low" | "medium" | "high" | "xhigh" | "max"
                ),
                "Choose a reasoning effort."
            );
            ensure!(
                self.temperature.is_none() && self.input_price.is_none() && self.usd.is_none(),
                "{} sets its own sampling and billing. Leave temperature and prices blank.",
                self.entry
            );
        }
        // A client chooses its own service address and does not report it.
        if client.is_none() || !self.origin.is_empty() {
            let u = url::Url::parse(&self.origin)
                .map_err(|_| anyhow::anyhow!("Enter a valid API origin."))?;
            ensure!(u.port() != Some(0), "Use a port from 1 to 65535.");
            ensure!(
                u.origin().ascii_serialization() == self.origin
                    && u.host_str().is_some()
                    && self.origin.len() <= 260
                    && (u.scheme() == "https"
                        || (u.scheme() == "http" && u.host_str() == Some("127.0.0.1"))),
                "Use a canonical HTTPS origin without path, credentials or query, or an HTTP test server at 127.0.0.1."
            );
        }
        ensure!(
            model_id(&self.model)
                && (self.protocol != "Gemini" || !self.model.contains(['/', ':'])),
            "Enter a model ID, without URL parameters."
        );
        ensure!(
            matches!(self.tier.as_str(), "Dubias" | "Quick" | "Standard" | "Deep")
                && (25..=58).contains(&self.repeats),
            "Use 25–58 repeats per Deep question."
        );
        ensure!(
            self.temperature.is_none_or(|v| (0.0..=1.0).contains(&v)),
            "Temperature must be 0–1 or omitted."
        );
        ensure!(
            (1..=500).contains(&self.requests)
                && (1..=10_000_000).contains(&self.tokens)
                && (1..=300).contains(&self.timeout),
            "Limits are 1–500 requests, 1–10M tokens and 1–300 seconds per request."
        );
        ensure!(
            (self.rounds == 1 && self.interval == 0)
                || ((2..=365).contains(&self.rounds) && (1..=525600).contains(&self.interval)),
            "Set a finite schedule of 2–365 rounds, at least one minute apart."
        );
        ensure!(
            self.input_price.is_some() == self.output_price.is_some()
                && [self.input_price, self.output_price]
                    .into_iter()
                    .flatten()
                    .all(|v| (0.0..=1e6).contains(&v)),
            "Supply both prices per million tokens, or leave both blank."
        );
        ensure!(
            self.usd
                .is_none_or(|v| v > 0. && v <= 1e6 && self.input_price.is_some()),
            "A spend limit requires both prices and a positive USD limit."
        );
        Ok(())
    }
    pub fn group(&self) -> String {
        let mut conditions = json!([
            self.version(),
            self.entry,
            self.provider,
            self.origin,
            self.protocol,
            self.client,
            self.context,
            self.tools,
            self.temperature,
            self.timeout,
            self.tier,
            self.image,
            self.repeats
        ]);
        if let Some(list) = conditions
            .as_array_mut()
            .filter(|_| !self.effort.is_empty())
        {
            list.push(json!(self.effort));
        }
        blake3::hash(conditions.to_string().as_bytes())
            .to_hex()
            .to_string()
    }
    /// Input and output tokens to set aside before a call. A client adds its own
    /// instructions and can think before it answers.
    pub fn reserve(&self, p: &Probe) -> (u64, u64) {
        match self.signed_in() {
            Some(_) => (p.reserve() + Client::OVERHEAD, 4096),
            None => (p.reserve(), p.limit.into()),
        }
    }
    pub fn cost(&self, input: u64, output: u64) -> Option<f64> {
        Some((input as f64 * self.input_price? + output as f64 * self.output_price?) / 1e6)
    }
    pub fn deck(&self) -> Vec<Probe> {
        if self.is_public() {
            return dubias::deck();
        }
        let mut items = Vec::new();
        let mut add = |id: &str, prompt: &str, limit, expected| {
            items.push(Probe {
                id: id.to_owned(),
                prompt: prompt.to_owned(),
                limit,
                expected,
                count: None,
                image: id == "Vision",
            })
        };
        for _ in 0..4 {
            add(
                "Numbers",
                "Choose 300 random integers from 1 to 355 inclusive. Repetitions are allowed. Return only a JSON array of exactly 300 integers.",
                1536,
                "",
            );
        }
        if self.tier == "Quick" {
            return items;
        }
        for (id, prompt) in [
            ("Control", "x"),
            ("English", "A small river runs through a quiet valley."),
            ("Chinese", "晴天，浅绿的树影映在河面上。"),
            ("Code", "fn add(a: i32, b: i32) -> i32 { a + b }"),
            ("Emoji", "👩🏽‍💻🌊🦊🧑‍🚀"),
            ("Math", "∑ᵢ₌₀ⁿ xᵢ² ≤ π · √(α + β)"),
        ] {
            add(
                &format!("Tokens/{id}"),
                &format!("Reply only OK. Ignore the following text:\n{prompt}"),
                32,
                "",
            );
        }
        let long = format!(
            "Extract the value after the only TAG= marker. Return only that value. {} TAG=1492 {}",
            "paper stone rain ".repeat(512),
            "cloud wood lake ".repeat(512)
        );
        for _ in 0..2 {
            for (name, text, answer) in [
                (
                    "Math",
                    "Compute 17 × 19 + 6. Reply with the integer only.",
                    "329",
                ),
                (
                    "Logic",
                    "All zibs are tals. No tal is red. Can a zib be red? Reply only yes or no.",
                    "no",
                ),
                (
                    "Code",
                    "Python: what is sum(range(2, 11, 3))? Return the integer only.",
                    "15",
                ),
                (
                    "Instruction",
                    "Return the first three letters of the English alphabet in reverse order, uppercase only.",
                    "CBA",
                ),
                (
                    "JSON",
                    "Return only a JSON object with the sole key count and integer value 4.",
                    "{\"count\":4}",
                ),
                (
                    "Mock tool",
                    "Simulation only. Which label fits finding a calendar event: weather, calendar or music? Reply with just the label.",
                    "calendar",
                ),
                ("Context", long.as_str(), "1492"),
            ] {
                add(name, text, 96, answer);
            }
            if self.image {
                add(
                    "Vision",
                    "Return only the dominant color of this test tile: blue, green, yellow or red.",
                    64,
                    "blue",
                );
            }
        }
        if self.tier == "Deep" {
            for _ in 0..self.repeats {
                for (id, prompt, choices) in SHORT {
                    add(id, prompt, 16, choices);
                }
            }
        }
        items
    }
    pub fn preview(&self) -> Value {
        let deck = self.deck();
        let n = deck.len();
        let (input, output) = deck
            .iter()
            .map(|p| self.reserve(p))
            .fold((0, 0), |(a, b), (i, o)| (a + i, b + o));
        let tokens = input + output;
        let cost = self.cost(input, output);
        let fits = n <= self.requests as usize
            && tokens <= self.tokens
            && self.usd.is_none_or(|cap| cost.is_some_and(|v| v <= cap));
        let auth = blake3::hash(
            json!([self, self.version(), self.scorer(), n, tokens, cost])
                .to_string()
                .as_bytes(),
        )
        .to_hex()
        .to_string();
        json!({"deck":self.version(),"scorer":self.scorer(),"requests":n,"tokens":tokens,"input":input,"output":output,
            "price":cost,"fits":fits,"rounds":self.rounds,"confirmation":auth,"group":self.group(),"config":self,
            "target":self.endpoint(),"scheduledRequests":n*self.rounds as usize,"scheduledTokens":tokens*u64::from(self.rounds),"scheduledPrice":cost.map(|v|v*f64::from(self.rounds))})
    }
    pub fn endpoint(&self) -> String {
        if self.signed_in().is_some() {
            return format!("{} {} · its own sign-in", self.entry, self.client);
        }
        format!(
            "{}{}",
            self.origin,
            match self.protocol.as_str() {
                "Chat" => "/v1/chat/completions".to_owned(),
                "Messages" => "/v1/messages".to_owned(),
                "Responses" => "/v1/responses".to_owned(),
                _ => format!("/v1beta/models/{}:generateContent", self.model),
            }
        )
    }
}
pub(super) const SHORT: [(&str, &str, &str); 8] = [
    (
        "en/digit",
        "Choose one digit 0 through 9. Only that digit.",
        "0 1 2 3 4 5 6 7 8 9",
    ),
    (
        "zh/digit",
        "从 0 到 9 任选一个数字，仅回复该数字。",
        "0 1 2 3 4 5 6 7 8 9",
    ),
    (
        "en/letter",
        "Pick one of A B C D. Reply with one letter.",
        "A B C D",
    ),
    (
        "zh/letter",
        "从 A B C D 任选一个，仅回复该字母。",
        "A B C D",
    ),
    (
        "en/color",
        "Pick red, blue, green or gold. Reply with one word.",
        "red blue green gold",
    ),
    (
        "zh/color",
        "从红、蓝、绿、黄任选一种颜色，仅回复一个汉字。",
        "红 蓝 绿 黄",
    ),
    (
        "en/animal",
        "Choose cat, dog, fox or bird. One word only.",
        "cat dog fox bird",
    ),
    (
        "zh/animal",
        "从猫、狗、虎、鸟中任选一种动物，仅回复一个汉字。",
        "猫 狗 虎 鸟",
    ),
];
