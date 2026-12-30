use super::pricing::Estimate;
use crate::history::store::{link::CLASSES, read::Part};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

pub(super) fn is_tool(kind: &str) -> bool {
    matches!(kind, "Command" | "File tool" | "Image tool" | "Tool call")
}

// Absolute UTC hours keep repeated local wall-clock hours distinct. Split
// display hours can still share an absolute hour, so always union their masks.
#[derive(Clone, Default)]
pub(super) struct Minutes {
    hours: BTreeMap<i64, u64>,
    pub(super) count: usize,
}
impl Minutes {
    pub(super) fn add(&mut self, part: &Part) {
        let minute = part.slot.div_euclid(60_000);
        self.union(
            minute.div_euclid(60),
            u64::from(part.sums.minutes) << minute.rem_euclid(60),
        );
    }
    fn merge(&mut self, other: &Self) {
        for (&hour, &bits) in &other.hours {
            self.union(hour, bits);
        }
    }
    fn union(&mut self, hour: i64, bits: u64) {
        let occupied = self.hours.entry(hour).or_default();
        self.count += (bits & !*occupied).count_ones() as usize;
        *occupied |= bits;
    }
}

#[derive(Clone, Default)]
pub(super) struct Bucket {
    pub(super) estimate: Option<Box<Estimate>>,
    bytes: [i64; CLASSES.len()],
    sent: i64,
    received: i64,
    byte_samples: usize,
    input: Option<i64>,
    output: Option<i64>,
    cached: Option<i64>,
    written: Option<i64>,
    pub(super) tokens: Option<i64>,
    pub(super) responses: usize,
    tools: usize,
    missing: usize,
    unfinished: usize,
    events: usize,
    pub(super) threads: HashSet<usize>,
    models: HashSet<usize>,
    minutes: Minutes,
    pub(super) first: Option<i64>,
    pub(super) last: Option<i64>,
    ttft: i64,
    measurements: usize,
    timed_output: i64,
    elapsed: i64,
}
fn add(v: &mut Option<i64>, n: Option<i64>) {
    if let Some(n) = n {
        *v = Some(v.unwrap_or(0).saturating_add(n));
    }
}
impl Bucket {
    /// `models` are the ones it counts for here, without the unnamed one. `timed` is false in a
    /// split where the part counts for several values: the first token and the speed describe the
    /// whole turn.
    pub(super) fn add(&mut self, part: &Part, models: impl IntoIterator<Item = u32>, timed: bool) {
        let sums = part.sums;
        self.events += sums.events as usize;
        self.threads.insert(part.session as usize);
        self.models.extend(models.into_iter().map(|id| id as usize));
        self.minutes.add(part);
        self.first = self.first.into_iter().chain([part.first()]).min();
        self.last = self.last.max(Some(part.last()));
        self.tools += sums.calls as usize;
        self.responses += sums.responses as usize;
        self.missing += sums.partial as usize;
        self.unfinished += sums.unfinished as usize;
        add(&mut self.tokens, sums.total);
        add(&mut self.input, sums.input);
        add(&mut self.output, sums.output);
        add(&mut self.cached, sums.read);
        add(&mut self.written, sums.write);
        if timed {
            self.ttft += sums.first_token[0];
            self.measurements += sums.first_token[1] as usize;
            self.timed_output += sums.speed[0];
            self.elapsed += sums.speed[1];
        }
        for (sum, n) in self.bytes.iter_mut().zip(sums.classes) {
            *sum += n;
        }
        self.sent += sums.sent;
        self.received += sums.received();
        self.byte_samples += sums.sized as usize;
    }
    pub(super) fn merge(&mut self, other: &Self) {
        if let Some(cost) = other.estimate.as_deref() {
            self.estimate.get_or_insert_default().add(*cost);
        }
        for (sum, n) in self.bytes.iter_mut().zip(other.bytes) {
            *sum += n;
        }
        for (a, b) in [
            (&mut self.input, other.input),
            (&mut self.output, other.output),
            (&mut self.tokens, other.tokens),
            (&mut self.cached, other.cached),
            (&mut self.written, other.written),
        ] {
            add(a, b)
        }
        self.sent += other.sent;
        self.received += other.received;
        self.events += other.events;
        self.responses += other.responses;
        self.tools += other.tools;
        self.missing += other.missing;
        self.unfinished += other.unfinished;
        self.byte_samples += other.byte_samples;
        self.threads.extend(&other.threads);
        self.models.extend(&other.models);
        self.minutes.merge(&other.minutes);
        self.measurements += other.measurements;
        self.ttft += other.ttft;
        self.elapsed += other.elapsed;
        self.timed_output += other.timed_output;
        self.first = self.first.into_iter().chain(other.first).min();
        self.last = self.last.max(other.last);
    }
    /// Bytes, tokens, active minutes, sessions and models, as the charts count them.
    pub(super) fn amounts(&self) -> [Option<i64>; 5] {
        let count = |n: usize| Some(n as i64);
        [
            self.total_bytes(),
            self.tokens,
            count(self.minutes.count),
            count(self.threads.len()),
            count(self.models.len()),
        ]
    }
    pub(super) fn active(&self) -> bool {
        self.events > 0
    }
    pub(super) fn total_bytes(&self) -> Option<i64> {
        (self.byte_samples > 0).then(|| self.sent.saturating_add(self.received))
    }
    pub(super) fn session_tokens(&self) -> Option<i64> {
        self.input
            .zip(self.output)
            .map(|(i, o)| i.saturating_add(o))
            .or(self.tokens)
    }
    pub(super) fn value(&self) -> Value {
        let mut value = json!({"events":self.events,"threads":self.threads.len(),"models":self.models.len(),
            "minutes":self.minutes.count,"sent":self.sent,"received":self.received,"mix":self.bytes,
            "bytes":self.total_bytes(),
            "input":self.input,"output":self.output,"cached":self.cached,"written":self.written,
            "tokens":self.tokens,"responses":self.responses,"missing":self.missing,
            "unfinished":self.unfinished,"tools":self.tools,
            "first":self.first,"last":self.last,"ttft":self.ttft.checked_div(self.measurements as i64),
            "speed":(self.elapsed>0).then(||self.timed_output as f64*1000./self.elapsed as f64)});
        if let Some(cost) = &self.estimate {
            value["estimate"] = json!(cost);
        }
        value
    }
}

pub(super) fn rank(rows: impl IntoIterator<Item = (String, Bucket)>) -> Vec<Value> {
    rows.into_iter()
        .map(|(name, b)| {
            let mut row = json!({"name":name});
            row["stats"] = b.value();
            row
        })
        .collect()
}

#[derive(Default)]
pub(super) struct PlotBucket {
    pub(super) stats: Bucket,
    pub(super) apps: BTreeMap<String, Bucket>,
    pub(super) models: BTreeMap<String, Bucket>,
}

impl PlotBucket {
    // Only groups active today can change. Keep prefix counts sparse even for multi-year ranges.
    pub(super) fn cumulative_groups(&self, start: i64, day: &Self) -> Value {
        fn changes(all: &BTreeMap<String, Bucket>, today: &BTreeMap<String, Bucket>) -> Value {
            today
                .keys()
                .map(|name| {
                    let b = &all[name];
                    let value = json!({
                        "bytes": b.total_bytes(), "tokens": b.tokens, "minutes": b.minutes.count,
                        "threads": b.threads.len(), "models": b.models.len()
                    });
                    (name.clone(), value)
                })
                .collect()
        }
        let mut result = json!({"start": start});
        result["apps"] = changes(&self.apps, &day.apps);
        result["models"] = changes(&self.models, &day.models);
        result
    }

    pub(super) fn merge(&mut self, other: &Self) {
        self.stats.merge(&other.stats);
        for (name, bucket) in &other.apps {
            self.apps.entry(name.clone()).or_default().merge(bucket);
        }
        for (name, bucket) in &other.models {
            self.models.entry(name.clone()).or_default().merge(bucket);
        }
    }

    pub(super) fn summarize(self) -> IntervalSummary {
        IntervalSummary {
            stats: self.stats,
            apps: rank(self.apps),
            models: rank(self.models),
        }
    }
}

/// The breakdowns are finished rows, because only the totals are added up further.
pub(super) struct IntervalSummary {
    pub(super) stats: Bucket,
    apps: Vec<Value>,
    models: Vec<Value>,
}

impl IntervalSummary {
    pub(super) fn point(self, start: i64, end: i64, running: Option<&mut Bucket>) -> Value {
        let stats = if let Some(total) = running {
            total.merge(&self.stats);
            total.value()
        } else {
            self.stats.value()
        };
        let mut point = json!({"start":start,"end":end});
        point["stats"] = stats;
        point["apps"] = Value::Array(self.apps);
        point["models"] = Value::Array(self.models);
        point
    }
}
