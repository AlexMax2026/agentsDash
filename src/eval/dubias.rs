//! Public, closed-set rankings are independent of the user's calibrated references.
use super::*;
use lmfpd::{Decision, Detector, LoadOptions, Output};
use std::{fs, sync::LazyLock};

pub(super) const VERSION: &str = "dubias-environment-01-1768216";
pub(super) const SCORER: &str = "lmfpd-0.4.0-1768216";
const BANK: &[u8] = include_bytes!("dubias/bank.json");
const DETECTOR: &[u8] = include_bytes!("dubias/shared_detector.bin.zst");

#[derive(Deserialize)]
struct Question {
    id: String,
    prompt: String,
    count: usize,
}

static QUESTIONS: LazyLock<[Question; 3]> = LazyLock::new(|| {
    serde_json::from_str(include_str!("dubias/questions.json")).expect("embedded Dubias questions")
});

pub(super) fn deck() -> Vec<Probe> {
    QUESTIONS
        .iter()
        .map(|q| Probe {
            id: q.id.clone(),
            prompt: q.prompt.clone(),
            limit: 1536,
            image: false,
            count: Some(q.count),
            expected: "",
        })
        .collect()
}

// Drop out-of-range integers, as the SDK does. It scores the requested prefix and
// requires at least 55% of each sequence (minimum 80) even in strict mode.
pub(super) fn normalize(text: &str, count: usize) -> Option<Vec<usize>> {
    let text = text
        .strip_prefix("```json")
        .and_then(|v| v.strip_suffix("```"))
        .unwrap_or(text);
    let mut numbers: Vec<i64> = serde_json::from_str(text).ok()?;
    numbers.retain(|n| (1..=355).contains(n));
    if numbers.len() < (count * 55).div_ceil(100).max(80) {
        return None;
    }
    numbers.truncate(count);
    Some(numbers.into_iter().map(|n| n as usize).collect())
}

fn pending_label(run: i64, probe: &str) -> String {
    format!("dubias:{run}:{probe}")
}

// The SDK needs order across all three replies. Preserve it only for the
// unfinished round, including a pause or a worker restart.
pub(super) fn protect(paths: &Paths, run: i64, s: &mut Sample) {
    if let Some(sequence) = s.sequence.take() {
        s.pending = secrets::seal(paths, &pending_label(run, &s.probe), sequence.as_bytes()).ok();
        if s.pending.is_none() {
            s.state = "Could not protect sequence".into();
            s.feature.clear();
            s.number_digest = None;
            s.detail = None;
        }
    }
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

static CATALOG: LazyLock<Catalog> =
    LazyLock::new(|| serde_json::from_slice(BANK).expect("embedded Dubias catalog"));

pub(super) fn model_count() -> usize {
    CATALOG.models.len()
}

// The bank writes claude-opus-5.5. APIs and clients write claude-opus-5-5, and may
// add a provider prefix or a release date.
pub(super) fn public_id(model: &str) -> Option<&'static str> {
    let mut ids = CATALOG.models.iter().map(|entry| entry.id.as_str());
    let name = model.rsplit('/').next().unwrap_or(model);
    let name = name
        .rsplit_once('-')
        .filter(|(_, date)| date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(head, _)| head);
    ids.clone()
        .find(|id| *id == model)
        .or_else(|| ids.find(|id| *id == name || id.replace('.', "-") == name))
}

/// Claude models in the bank, as Claude Code spells them.
pub(super) fn claude_ids() -> Vec<String> {
    CATALOG
        .models
        .iter()
        .filter(|entry| entry.id.starts_with("claude-"))
        .map(|entry| entry.id.replace('.', "-"))
        .collect()
}

fn detector() -> Result<Detector> {
    // lmfpd's single absolute directory source bypasses both downloads and its
    // background updater. The temporary directory contains public assets only.
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::write(root.join("unified_bank.json"), BANK)?;
    let file = fs::File::create(root.join("shared_detector.bin"))?;
    zstd::stream::copy_decode(DETECTOR, file)?;
    let sources = vec![
        root.to_str()
            .context("Invalid temporary directory")?
            .to_owned(),
    ];
    Ok(Detector::load(&LoadOptions {
        sources,
        cache: Default::default(),
        ttl: 0.,
    })?)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Ranking {
    pub models: usize,
    pub built_at: String,
    pub detector: String,
    pub method: String,
    pub requested_rank: Option<usize>,
    pub top: Vec<Value>,
    pub reason: Option<String>,
    pub license: String,
}

fn rank(model: &str, samples: &[Sample], job: Option<(&Paths, i64)>) -> Result<Ranking> {
    ensure!(samples.len() == QUESTIONS.len(), "Incomplete round");
    let outputs = samples
        .iter()
        .zip(QUESTIONS.iter())
        .map(|(s, q)| {
            ensure!(s.state == "Valid" && s.probe == q.id, "Unexpected sample");
            let text = if let Some((paths, run)) = job {
                let blob = s.pending.clone().context("Missing sequence")?;
                String::from_utf8(secrets::unseal(paths, &pending_label(run, &s.probe), blob)?)?
            } else {
                s.sequence.clone().context("Missing import sequence")?
            };
            Ok(Output {
                text,
                expected_count: q.count as u64,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let detector = detector()?;
    let result = detector.analyze(&outputs, true)?;
    let models = model_count();
    let reason = match result.decision {
        Decision::Scored => None,
        Decision::NotModel => {
            Some("The sequence pattern falls outside the detector’s model samples.".into())
        }
        _ => Some("The detector could not score all three sequences.".into()),
    };
    let requested = public_id(model).unwrap_or(model);
    let requested_rank = result
        .results
        .iter()
        .position(|r| r.model == requested)
        .map(|i| i + 1);
    let top = result
        .results
        .iter()
        .take(3)
        .map(|r| {
            json!({
                "model":r.model, "family":r.family_name, "score":r.score
            })
        })
        .collect();
    Ok(Ranking {
        models,
        built_at: detector.built_at().into(),
        detector: result.model_version.base_sha256,
        method: result.method,
        requested_rank,
        top,
        reason,
        license: include_str!("dubias/LICENSE").into(),
    })
}

pub(super) fn scorable(c: &Config, samples: &[Sample]) -> bool {
    c.is_public() && samples.len() == QUESTIONS.len() && samples.iter().all(|s| s.state == "Valid")
}

pub(super) fn evaluate(
    c: &Config,
    samples: &[Sample],
    job: Option<(&Paths, i64)>,
) -> Option<Ranking> {
    if !scorable(c, samples) {
        return None;
    }
    // A local scorer failure must still finalize the paid round.
    rank(&c.model, samples, job).ok()
}
