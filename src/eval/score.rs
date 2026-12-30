use super::*;
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Sample {
    pub probe: String,
    pub state: String,
    pub at: i64,
    pub code: u16,
    pub ip: String,
    pub input: Option<u64>,
    pub output: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    pub cached: Option<u64>,
    pub written: Option<u64>,
    pub sent: u64,
    pub received: u64,
    pub first_ms: Option<u64>,
    pub elapsed: u64,
    pub returned: String,
    pub fingerprint: String,
    pub detail: Option<String>,
    pub feature: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number_digest: Option<String>,
    #[serde(skip)]
    pub sequence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<Vec<u8>>,
}
fn refused(answer: &str) -> bool {
    let normalized = answer.to_lowercase().replace(['’', '‘', 'ʼ', '＇'], "'");
    let text = normalized.trim_start();
    text.starts_with("抱歉")
        || text.starts_with("对不起")
        || [
            "sorry",
            "i'm sorry",
            "i am sorry",
            "i cannot",
            "i can't",
            "i can not",
            "i won't",
            "i will not",
            "i'm unable",
            "i am unable",
            "i refuse",
        ]
        .iter()
        .any(|prefix| {
            text.strip_prefix(prefix)
                .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric()))
        })
        || (text.starts_with("as an ai")
            && ["i won't", "i cannot", "i can't", "i am unable"]
                .iter()
                .any(|phrase| text.contains(phrase)))
}

fn ability(p: &Probe, answer: &str) -> Option<bool> {
    let choice = |choices: &[&str]| choices.iter().any(|s| answer.eq_ignore_ascii_case(s));
    let valid = match p.id.as_str() {
        "Math" | "Code" | "Context" => {
            let digits = answer.strip_prefix(['+', '-']).unwrap_or(answer);
            !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())
        }
        "Logic" => choice(&["yes", "no"]),
        "Mock tool" => choice(&["weather", "calendar", "music"]),
        "Vision" => choice(&["blue", "green", "yellow", "red"]),
        "JSON" => return Some(serde_json::from_str::<Value>(answer).ok()? == json!({"count":4})),
        "Instruction" => {
            return (answer.len() == 3 && answer.bytes().all(|c| c.is_ascii_uppercase()))
                .then_some(answer == p.expected);
        }
        _ => false,
    };
    valid.then(|| answer.eq_ignore_ascii_case(p.expected))
}

impl Sample {
    pub fn extract(&mut self, p: &Probe, text: &str, details: bool) {
        let answer = text.trim();
        if answer.is_empty() {
            self.state = "Empty".into();
            return;
        }
        if refused(answer) {
            self.state = "Refused".into();
            return;
        }
        if self.input.is_none() || self.output.is_none() {
            self.state = "Missing usage".into();
            return;
        }
        let mut detail = String::new();
        if let Some(count) = p.count {
            let Some(numbers) = dubias::normalize(answer, count) else {
                self.state = "Invalid sequence".into();
                return;
            };
            let sequence = encode(&numbers).expect("integers serialize");
            self.feature = vec![numbers.len() as u32];
            self.number_digest = Some(blake3::hash(sequence.as_bytes()).to_hex().to_string());
            if details {
                detail = sequence.clone();
            }
            self.sequence = Some(sequence);
        } else if p.id == "Numbers" {
            // Models miscount long lists. The scoring compares shares, so the length can vary.
            let Some(numbers) = dubias::normalize(answer, 300) else {
                self.state = "Invalid sequence".into();
                return;
            };
            self.feature = vec![0; 355 + 10 + 2 + 10 + 3];
            for &n in &numbers {
                self.feature[n - 1] += 1;
                self.feature[355 + (n - 1) * 10 / 355] += 1;
                self.feature[365 + n % 2] += 1;
                self.feature[367 + n % 10] += 1;
            }
            for pair in numbers.windows(2) {
                self.feature[match pair[0].cmp(&pair[1]) {
                    std::cmp::Ordering::Less => 377,
                    std::cmp::Ordering::Equal => 378,
                    std::cmp::Ordering::Greater => 379,
                }] += 1;
            }
            // Histograms discard order. Preserve a one-way summary of the canonical sequence.
            let canonical = serde_json::to_string(&numbers).expect("integers serialize");
            self.number_digest = Some(blake3::hash(canonical.as_bytes()).to_hex().to_string());
            if details {
                detail = canonical;
            }
        } else if p.id.starts_with("Tokens/") {
            let Some(n) = self
                .input
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| *v > 0)
            else {
                self.state = "Missing usage".into();
                return;
            };
            self.feature = vec![n];
            detail = format!("{n} input tokens");
        } else if p.id.contains('/') {
            if self.output != Some(1) {
                self.state = "Not one reported token".into();
                return;
            }
            let choices = p.expected.split_whitespace().collect::<Vec<_>>();
            let normalized = answer.trim_matches(['.', '。', '"', '\'']).trim();
            let Some(index) = choices
                .iter()
                .position(|a| a.eq_ignore_ascii_case(normalized))
            else {
                self.state = "Invalid short answer".into();
                return;
            };
            self.feature = vec![0; choices.len()];
            self.feature[index] = 1;
            detail = choices[index].to_owned()
        } else {
            let Some(pass) = ability(p, answer) else {
                self.state = "Off format".into();
                return;
            };
            self.feature = vec![u32::from(pass)];
            detail = if pass {
                p.expected
            } else {
                "[Incorrect answer hidden]"
            }
            .to_owned()
        }
        self.state = "Valid".into();
        if details {
            self.detail = Some(detail)
        }
    }
    pub fn charge(&self, c: &Config, p: &Probe) -> (u64, Option<f64>) {
        if self.input.is_none()
            && let Some(total) = self.total
        {
            // Cap future requests at the worst possible price. The ledger
            // records the measured total but no invented split or spend.
            let ceiling = c
                .cost(total, 0)
                .zip(c.cost(0, total))
                .map(|(i, o)| i.max(o));
            return (total, ceiling);
        }
        let (input, output) = c.reserve(p);
        let i = self
            .input
            .unwrap_or_else(|| input + self.cached.unwrap_or(0) + self.written.unwrap_or(0));
        let o = self.output.unwrap_or(output);
        (i + o, c.cost(i, o))
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Profile {
    #[serde(default)]
    pub scorer: String,
    pub digest: Option<String>,
    pub holdout_digest: Option<String>,
    #[serde(default)]
    pub stability_by_family: BTreeMap<String, f64>,
    #[serde(default)]
    pub noise: BTreeMap<String, f64>,
    #[serde(default)]
    pub thresholds: BTreeMap<String, f64>,
    pub count: usize,
    pub valid: usize,
    pub usable: bool,
    pub reasons: BTreeMap<String, usize>,
    pub returned: BTreeMap<String, usize>,
    pub fingerprints: BTreeMap<String, usize>,
    pub latency: Option<u64>,
    pub single_token: usize,
    pub parts: BTreeMap<String, Part>,
    pub stability: Option<f64>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Part {
    pub n: usize,
    pub values: Vec<f64>,
    latency: Option<u64>,
    pub failed: usize,
    #[serde(skip)]
    times: Vec<u64>,
}
fn median(v: &mut [u64]) -> Option<u64> {
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}
fn collect<'a>(samples: impl Iterator<Item = &'a Sample>) -> Profile {
    let mut profile = Profile::default();
    let mut latencies = vec![];
    for s in samples {
        profile.count += 1;
        let part = profile.parts.entry(s.probe.clone()).or_default();
        if !s.returned.is_empty() {
            *profile.returned.entry(s.returned.clone()).or_default() += 1
        }
        if !s.fingerprint.is_empty() {
            *profile
                .fingerprints
                .entry(s.fingerprint.clone())
                .or_default() += 1
        }
        if s.state != "Valid" || s.feature.is_empty() {
            *profile.reasons.entry(s.state.clone()).or_default() += 1;
            part.failed += 1;
            continue;
        }
        if let Some(ms) = s.first_ms {
            latencies.push(ms);
            part.times.push(ms)
        }
        if (s.probe.starts_with("en/") || s.probe.starts_with("zh/")) && s.output == Some(1) {
            profile.single_token += 1
        }
        part.n += 1;
        profile.valid += 1;
        part.values.resize(s.feature.len(), 0.);
        for (val, x) in part.values.iter_mut().zip(&s.feature) {
            *val += *x as f64
        }
    }
    for part in profile.parts.values_mut() {
        part.latency = median(&mut part.times);
        for x in &mut part.values {
            *x /= part.n as f64
        }
    }
    profile.latency = median(&mut latencies);
    profile
}
// Bind only ordered scoring evidence. Time, routing and billing metadata can change on replay.
pub(super) fn digest(samples: &[Sample]) -> Option<String> {
    let mut hash = blake3::Hasher::new();
    for s in samples {
        if s.probe.is_empty() || s.state.is_empty() || (s.state == "Valid" && s.feature.is_empty())
        {
            return None;
        }
        let mut number = s.number_digest.clone();
        if s.probe == "Numbers" && s.state == "Valid" && number.is_none() {
            // Detailed samples of earlier versions retained canonical numbers, ordinary samples did not.
            let raw = s.detail.as_deref()?;
            let values: Vec<usize> = serde_json::from_str(raw).ok()?;
            if values.len() != 300 || values.iter().any(|n| !(1..=355).contains(n)) {
                return None;
            }
            number = Some(
                blake3::hash(encode(&values).ok()?.as_bytes())
                    .to_hex()
                    .to_string(),
            );
        }
        hash.update(
            encode(&(&s.probe, &s.state, &s.feature, number))
                .ok()?
                .as_bytes(),
        );
    }
    (!samples.is_empty()).then(|| hash.finalize().to_hex().to_string())
}

pub(super) fn profile(c: &Config, samples: &[Sample]) -> Profile {
    let mut profile = collect(samples.iter());
    let deck = c.deck();
    profile.scorer = c.scorer().to_owned();
    if samples.len() == deck.len() {
        profile.digest = digest(samples);
    }
    if c.is_public() {
        profile.usable = profile.valid == deck.len() && profile.count == deck.len();
        return profile;
    }
    let mut counts = BTreeMap::new();
    let mut halves = [Vec::new(), Vec::new()];
    for s in samples {
        let n = counts.entry(&s.probe).or_insert(0);
        halves[*n % 2].push(s);
        *n += 1;
    }
    let [a, b] = halves;
    if let Some(split) = distance(&collect(a.into_iter()), &collect(b.into_iter())) {
        profile.stability = Some(split.total);
        profile.stability_by_family = split.families;
    }
    profile.usable = profile.count == deck.len()
        && profile.valid * 5 >= deck.len() * 4
        && (c.tier == "Quick"
            || profile
                .parts
                .iter()
                .filter(|(k, p)| !k.contains('/') && k.as_str() != "Numbers" && p.n > 0)
                .count()
                >= 4)
        && profile.parts.get("Numbers").is_some_and(|v| v.n >= 3)
        && (c.tier == "Quick"
            || profile
                .parts
                .iter()
                .filter(|(k, p)| k.starts_with("Tokens/") && p.n > 0)
                .count()
                >= 4)
        && (c.tier != "Deep"
            || profile
                .parts
                .iter()
                .filter(|(k, p)| (k.starts_with("en/") || k.starts_with("zh/")) && p.n >= 20)
                .count()
                == 8);
    profile
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub(super) struct Distance {
    pub total: f64,
    pub items: BTreeMap<String, f64>,
    pub families: BTreeMap<String, f64>,
}
fn jsd(a: &[f64], b: &[f64]) -> f64 {
    let (x, y) = (a.iter().sum::<f64>(), b.iter().sum::<f64>());
    if x == 0. || y == 0. {
        return 1.;
    }
    a.iter()
        .zip(b)
        .map(|(&l, &r)| {
            let (p, q) = (l / x, r / y);
            let m = (p + q) / 2.;
            let term = |v: f64| if v == 0. { 0. } else { v * (v / m).log2() };
            (term(p) + term(q)) / 2.
        })
        .sum::<f64>()
        .clamp(0., 1.)
}
// One vote per method family. A 300-number reply is still one sample.
pub(super) fn distance(a: &Profile, b: &Profile) -> Option<Distance> {
    distance_for(a, b, |_| true)
}

fn distance_for(a: &Profile, b: &Profile, included: impl Fn(&str) -> bool) -> Option<Distance> {
    let mut d = Distance::default();
    let mut families: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for (id, x) in &a.parts {
        let Some(y) = b.parts.get(id) else { continue };
        if x.n == 0 || y.n == 0 || x.values.len() != y.values.len() {
            continue;
        }
        let (u, v) = (&x.values, &y.values);
        if id == "Numbers" {
            if !included("numbers") {
                continue;
            }
            for (label, range) in [
                ("Frequency", 0..355),
                ("Range", 355..365),
                ("Parity", 365..367),
                ("Last digit", 367..377),
                ("Adjacent", 377..380),
            ] {
                let score = jsd(&u[range.clone()], &v[range]);
                d.items.insert(format!("Numbers/{label}"), score);
                families.entry("numbers").or_default().push(score)
            }
            continue;
        }
        let (family, value) = if id.starts_with("Tokens/") {
            ("tokenizer", (u[0] - v[0]).abs() / u[0].max(v[0]).max(1.))
        } else if id.contains('/') {
            ("short", jsd(u, v))
        } else {
            ("ability", (u[0] - v[0]).abs())
        };
        if included(family) {
            d.items.insert(id.clone(), value);
            families.entry(family).or_default().push(value)
        }
    }
    if families.is_empty() {
        return None;
    }
    for (family, values) in families {
        d.families.insert(
            family.to_owned(),
            values.iter().sum::<f64>() / values.len() as f64,
        );
    }
    d.total = d.families.values().sum::<f64>() / d.families.len() as f64;
    Some(d)
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Baseline {
    pub id: i64,
    pub model: String,
    pub source: i64,
    pub holdout: i64,
    pub created: i64,
    pub trusted: bool,
    pub threshold: f64,
    pub calibration: f64,
    pub profile: Profile,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Candidate {
    pub model: String,
    pub baseline: i64,
    pub trusted: bool,
    pub threshold: f64,
    pub thresholds: BTreeMap<String, f64>,
    pub distance: Distance,
    pub matched: bool,
}
pub(super) fn candidates(p: &Profile, refs: &[Baseline]) -> Vec<Candidate> {
    if !p.usable {
        return vec![];
    }
    let mut ranking: Vec<_> = refs
        .iter()
        .filter_map(|b| {
            let distance = distance_for(p, &b.profile, |family| {
                b.profile.thresholds.contains_key(family)
            })?;
            Some(Candidate {
                model: b.model.clone(),
                baseline: b.id,
                trusted: b.trusted,
                threshold: b.threshold,
                thresholds: b.profile.thresholds.clone(),
                matched: distance
                    .families
                    .iter()
                    .all(|(family, value)| *value <= b.profile.thresholds[family]),
                distance,
            })
        })
        .collect();
    ranking.sort_by(|a, b| {
        a.distance
            .total
            .total_cmp(&b.distance.total)
            .then(a.baseline.cmp(&b.baseline))
    });
    ranking
}
