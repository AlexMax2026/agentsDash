//! What one session did on one UTC day, added up by quarter hour and profile list.
//!
//! ```text
//! data     = checksum, 4 bytes | rows
//! row      = slot gap | profile, repeated while its lowest bit is 1 | field bits | values
//! values   = one varint per field bit, in ascending order. The price groups are bit 29
//! groups   = one byte of group bits | responses, input, output, read, write per group
//! ```
//!
//! The checksum is that of a `Seal` with the number of the table row, over the rows. A field
//! without a bit is 0 or, for tokens, was not reported.
use super::{
    DAY, Fact, Kind, Linked, SLOT,
    codec::{self, Role, Seal},
    ids::EventId,
    link,
};
use crate::activity::adapters::{Author, Usage};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

const SLOTS: usize = (DAY / SLOT) as usize;
const MINUTE: i64 = 60_000;
/// Input sizes where a listed price changes, in the order in which they were added, which need not
/// be ascending. The group of a limit is on disk one position after it, so append only.
const LIMITS: [i64; 3] = [100_000, 200_000, 272_000];
/// The group of responses that cannot be priced. It comes first, so that no later limit moves it.
const UNPRICED: usize = 0;
const TIERS: usize = 1 + LIMITS.len();
/// Fields with one varint each, except for `GROUPS`. Their positions are on disk, so append only.
const FIELDS: usize = 36;
/// The bit of the price groups.
const GROUPS: usize = 29;
/// The first of the fields with `Tier::write_1h`, one per group.
const GROUPS_1H: usize = 32;

/// Responses whose input falls into one price range, or that cannot be priced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tier {
    pub responses: i64,
    // An absent count adds 0 here.
    pub input: i64,
    pub output: i64,
    pub read: i64,
    pub write: i64,
    /// The part of `write` that stays in the cache for an hour.
    pub write_1h: i64,
}
impl Tier {
    /// One response. None when no price fits it: input or output is missing, or a part of the
    /// input exceeds the whole.
    pub fn of(usage: &Usage) -> Option<Self> {
        let tier = Self {
            responses: 1,
            input: usage.input?,
            output: usage.output?,
            read: usage.read.unwrap_or(0),
            write: usage.write.unwrap_or(0),
            write_1h: usage.write_1h,
        };
        // Input already includes both cache categories, and output includes reasoning.
        let plain = tier.input.checked_sub(tier.read)?.checked_sub(tier.write)?;
        (plain >= 0 && tier.write_1h <= tier.write).then_some(tier)
    }
    fn push(&mut self, usage: &Usage) {
        self.add(&Self {
            responses: 1,
            input: usage.input.unwrap_or(0),
            output: usage.output.unwrap_or(0),
            read: usage.read.unwrap_or(0),
            write: usage.write.unwrap_or(0),
            write_1h: usage.write_1h,
        });
    }
    fn add(&mut self, other: &Self) {
        self.each(other, i64::saturating_add);
    }
    fn subtract(&mut self, other: &Self) {
        self.each(other, i64::saturating_sub);
    }
    fn each(&mut self, other: &Self, change: fn(i64, i64) -> i64) {
        for (value, other) in self.values_mut().into_iter().zip(other.values()) {
            *value = change(*value, other);
        }
        self.write_1h = change(self.write_1h, other.write_1h);
    }
    // Both in the order on disk. `write_1h` was added later and is a field of its own there.
    fn values(&self) -> [i64; 5] {
        [
            self.responses,
            self.input,
            self.output,
            self.read,
            self.write,
        ]
    }
    fn values_mut(&mut self) -> [&mut i64; 5] {
        [
            &mut self.responses,
            &mut self.input,
            &mut self.output,
            &mut self.read,
            &mut self.write,
        ]
    }
}

/// What the sums take from one event. Reports fill it from a `Scan`, without building a `Fact`.
#[derive(Clone, Copy, Debug)]
pub struct Counted<'a> {
    pub kind: Kind,
    pub class: u8,
    pub bytes: Option<i64>,
    pub usage: Option<&'a Usage>,
    pub first_token: Option<i64>,
    pub speed: Option<(i64, i64)>,
    pub author: Option<Author>,
}
impl<'a> From<&'a Fact> for Counted<'a> {
    fn from(fact: &'a Fact) -> Self {
        Self {
            kind: fact.kind,
            class: fact.class,
            bytes: fact.bytes,
            usage: fact.usage.as_deref(),
            first_token: fact.first_token,
            speed: fact.speed,
            author: fact.author,
        }
    }
}
impl Counted<'_> {
    /// For a message between client and model: 0 sent, 1 received. What a client notes about its own
    /// commands and an interruption stands in the user's place too, but is not a message.
    pub fn message(&self) -> Option<usize> {
        let note = matches!(self.author, Some(Author::Local | Author::Stop));
        self.kind.message().filter(|_| !note)
    }
}

/// Totals of some events. Everything saturates instead of overflowing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sums {
    pub events: i64,
    /// The active minutes of the slot, bit 0 to 14.
    pub minutes: u16,
    /// Milliseconds from the start of the slot to the first event, and from there to the last.
    pub offset: i64,
    pub span: i64,
    /// Events with a known size.
    pub sized: i64,
    pub sent: i64,
    /// Bytes by content class, sent and received. Received bytes are their sum minus `sent`.
    pub classes: [i64; 8],
    pub calls: i64,
    pub responses: i64,
    /// Responses without a total.
    pub partial: i64,
    /// Responses with `Usage::unfinished`.
    pub unfinished: i64,
    /// Messages sent to the model and received from it, by `Counted::message`.
    pub messages: [i64; 2],
    /// Prompts that a person wrote, whether or not the session is a subagent.
    pub person: i64,
    // None when no event reported the number. Some(0) means that the client reported 0.
    pub input: Option<i64>,
    pub output: Option<i64>,
    pub read: Option<i64>,
    pub write: Option<i64>,
    /// The part of `write` that stays in the cache for an hour.
    pub write_1h: i64,
    pub total: Option<i64>,
    /// Sum of the times to the first token in milliseconds, and how many there are.
    pub first_token: [i64; 2],
    /// Output tokens and milliseconds of finished turns.
    pub speed: [i64; 2],
    /// Responses that cannot be priced, then those above 100,000, 200,000 and 272,000 input tokens.
    /// Each response is in at most one, that of the highest limit it exceeds.
    pub tiers: [Tier; TIERS],
}
impl Sums {
    /// Adds another set. `minutes`, `offset` and `span` come out right only for two sets of the
    /// same slot, so a caller that joins slots must track activity itself.
    pub fn add(&mut self, other: &Self) {
        if other.events > 0 {
            self.reach(other.offset, other.offset.saturating_add(other.span));
        }
        self.minutes |= other.minutes;
        for (sum, value) in [
            (&mut self.events, other.events),
            (&mut self.sized, other.sized),
            (&mut self.sent, other.sent),
            (&mut self.calls, other.calls),
            (&mut self.responses, other.responses),
            (&mut self.partial, other.partial),
            (&mut self.unfinished, other.unfinished),
            (&mut self.write_1h, other.write_1h),
            (&mut self.person, other.person),
        ] {
            *sum = sum.saturating_add(value);
        }
        for (sum, value) in [
            (&mut self.classes[..], &other.classes[..]),
            (&mut self.messages, &other.messages),
            (&mut self.first_token, &other.first_token),
            (&mut self.speed, &other.speed),
        ] {
            for (sum, value) in sum.iter_mut().zip(value) {
                *sum = sum.saturating_add(*value);
            }
        }
        for (sum, value) in [
            (&mut self.input, other.input),
            (&mut self.output, other.output),
            (&mut self.read, other.read),
            (&mut self.write, other.write),
            (&mut self.total, other.total),
        ] {
            add_reported(sum, value);
        }
        for (tier, other) in self.tiers.iter_mut().zip(&other.tiers) {
            tier.add(other);
        }
    }

    pub fn bytes(&self) -> i64 {
        self.classes.iter().fold(0, |sum, n| sum.saturating_add(*n))
    }
    pub fn received(&self) -> i64 {
        self.bytes().saturating_sub(self.sent)
    }

    /// The responses with a price, split into those up to `limit` input tokens and those above it.
    /// Without a limit all are in the first part. None when no group starts at this limit, and
    /// then only the events themselves can tell.
    pub fn priced(&self, limit: Option<i64>) -> Option<[Tier; 2]> {
        let above = match limit {
            Some(limit) => above(&LIMITS, &self.tiers[UNPRICED + 1..], limit)?,
            None => Tier::default(),
        };
        let mut upto = Tier {
            responses: self.responses,
            input: self.input.unwrap_or(0),
            output: self.output.unwrap_or(0),
            read: self.read.unwrap_or(0),
            write: self.write.unwrap_or(0),
            write_1h: self.write_1h,
        };
        upto.subtract(&above);
        upto.subtract(&self.tiers[UNPRICED]);
        Some([upto, above])
    }

    /// Adds one event, `offset` milliseconds after the start of the slot.
    pub fn push(&mut self, event: &Counted, offset: i64) {
        self.reach(offset, offset);
        self.events += 1;
        self.minutes |= 1 << (offset / MINUTE);
        self.calls += i64::from(event.kind.is_tool());
        if let Some(direction) = event.message() {
            self.messages[direction] += 1;
        }
        self.person += i64::from(event.author == Some(Author::Person));
        if let Some(bytes) = event.bytes {
            // The sum of the classes has to stay complete, so an unknown class is not dropped.
            let class = &mut self.classes[usize::from(event.class.min(link::OTHER))];
            *class = class.saturating_add(bytes);
            self.sized += 1;
            if !event.kind.received() {
                self.sent = self.sent.saturating_add(bytes);
            }
        }
        if let Some(usage) = event.usage {
            self.push_usage(usage);
        }
        if let Some(ms) = event.first_token {
            self.first_token[0] = self.first_token[0].saturating_add(ms);
            self.first_token[1] += 1;
        }
        if let Some((tokens, ms)) = event.speed {
            self.speed[0] = self.speed[0].saturating_add(tokens);
            self.speed[1] = self.speed[1].saturating_add(ms);
        }
    }

    fn push_usage(&mut self, usage: &Usage) {
        self.responses += 1;
        self.partial += i64::from(usage.total.is_none());
        self.unfinished += i64::from(usage.unfinished);
        self.write_1h = self.write_1h.saturating_add(usage.write_1h);
        for (sum, value) in [
            (&mut self.input, usage.input),
            (&mut self.output, usage.output),
            (&mut self.read, usage.read),
            (&mut self.write, usage.write),
            (&mut self.total, usage.total),
        ] {
            add_reported(sum, value);
        }
        let tier = if Tier::of(usage).is_none() {
            Some(UNPRICED)
        } else {
            highest(&LIMITS, usage.input.unwrap_or(0)).map(|limit| UNPRICED + 1 + limit)
        };
        if let Some(tier) = tier {
            self.tiers[tier].push(usage);
        }
    }

    /// Extends the active time. Must run before `events` is raised.
    fn reach(&mut self, first: i64, last: i64) {
        let (start, end) = if self.events == 0 {
            (first, last)
        } else {
            let end = self.offset.saturating_add(self.span);
            (self.offset.min(first), end.max(last))
        };
        self.offset = start;
        self.span = end.saturating_sub(start);
    }

    /// The values by position on disk. None is left out.
    // Inlining this array into encode crashes LLVM 23's SLP vectorizer on Windows x64 (rustc 1.100.1).
    #[cfg_attr(all(windows, target_arch = "x86_64"), inline(never))]
    fn fields(&self) -> [Option<i64>; FIELDS] {
        let some = |value: i64| (value != 0).then_some(value);
        let [prompt, images, files, search, git, commands, tools, other] = self.classes.map(some);
        let [unpriced, above_100k, above_200k, above_272k] =
            self.tiers.map(|tier| some(tier.write_1h));
        [
            some(self.events),
            some(self.minutes.into()),
            some(self.offset),
            some(self.span),
            some(self.sized),
            some(self.sent),
            prompt,
            images,
            files,
            search,
            git,
            commands,
            tools,
            other,
            some(self.calls),
            some(self.responses),
            some(self.partial),
            some(self.messages[0]),
            some(self.messages[1]),
            some(self.person),
            self.input,
            self.output,
            self.read,
            self.write,
            self.total,
            some(self.first_token[0]),
            some(self.first_token[1]),
            some(self.speed[0]),
            some(self.speed[1]),
            // `GROUPS`, which `put_sums` writes.
            None,
            some(self.write_1h),
            some(self.unfinished),
            unpriced,
            above_100k,
            above_200k,
            above_272k,
        ]
    }

    /// The opposite of `fields`. `values` holds 0 where `bits` has none, and `tiers` what the price
    /// groups themselves say.
    fn from_fields(bits: u64, values: &[i64; FIELDS], mut tiers: [Tier; TIERS]) -> Result<Self> {
        let reported = |at: usize| (bits >> at & 1 == 1).then_some(values[at]);
        let mut classes = [0; 8];
        classes.copy_from_slice(&values[6..14]);
        for (tier, value) in tiers.iter_mut().zip(&values[GROUPS_1H..]) {
            tier.write_1h = *value;
        }
        Ok(Self {
            events: values[0],
            minutes: u16::try_from(values[1])?,
            offset: values[2],
            span: values[3],
            sized: values[4],
            sent: values[5],
            classes,
            calls: values[14],
            responses: values[15],
            partial: values[16],
            messages: [values[17], values[18]],
            person: values[19],
            input: reported(20),
            output: reported(21),
            read: reported(22),
            write: reported(23),
            total: reported(24),
            first_token: [values[25], values[26]],
            speed: [values[27], values[28]],
            write_1h: values[30],
            unfinished: values[31],
            tiers,
        })
    }
}

fn highest(limits: &[i64], input: i64) -> Option<usize> {
    (0..limits.len())
        .filter(|&at| input > limits[at])
        .max_by_key(|&at| limits[at])
}

fn above(limits: &[i64], groups: &[Tier], limit: i64) -> Option<Tier> {
    let mut sum = limits.contains(&limit).then(Tier::default)?;
    for (_, group) in limits.iter().zip(groups).filter(|(at, _)| **at >= limit) {
        sum.add(group);
    }
    Some(sum)
}

fn add_reported(sum: &mut Option<i64>, value: Option<i64>) {
    if let Some(value) = value {
        *sum = Some(sum.unwrap_or(0).saturating_add(value));
    }
}

/// By slot of the day, 0 to 95, and profile list.
pub type Rows = BTreeMap<(u8, Linked), Sums>;

/// Adds up events of one session and one day, in any order. Times before 1970 count as the start
/// of slot 0. Writing and rebuilding both use this function.
pub fn compute(facts: &[Fact]) -> Rows {
    let mut rows = Rows::new();
    // Neighbors mostly share a row, which saves looking it up for each event.
    for run in facts.chunk_by(|a, b| place(a).0 == place(b).0 && a.linked == b.linked) {
        let sums = rows
            .entry((place(&run[0]).0, run[0].linked.clone()))
            .or_default();
        for fact in run {
            sums.push(&fact.into(), place(fact).1);
        }
    }
    rows
}

fn place(fact: &Fact) -> (u8, i64) {
    let time = fact.time.max(0) % DAY;
    ((time / SLOT) as u8, time % SLOT)
}

/// The content of `rollup.data` in row `id`, whose arrival number is 0. The same rows give the
/// same bytes. Fails without rows, because a day without events has no rollup.
pub fn encode(id: EventId, rows: &Rows) -> Result<Vec<u8>> {
    ensure!(!rows.is_empty() && id.seq == 0, "Invalid rollup {id:?}");
    let mut out = Seal::space();
    let mut before = 0;
    for ((slot, linked), sums) in rows {
        codec::put(&mut out, u64::from(slot - before));
        before = *slot;
        let profiles = linked.as_slice();
        for (i, &profile) in profiles.iter().enumerate() {
            let more = i + 1 < profiles.len();
            codec::put(&mut out, u64::from(profile) << 1 | u64::from(more));
        }
        put_sums(&mut out, sums);
    }
    seal(id)?.close(&mut out);
    Ok(out)
}

fn seal(id: EventId) -> Result<Seal> {
    let id = id.pack()?;
    Ok(Seal {
        role: Role::Rollup,
        id,
    })
}

fn put_sums(out: &mut Vec<u8>, sums: &Sums) {
    let fields = sums.fields();
    let groups = bits(&sums.tiers.map(|tier| tier != Tier::default()));
    let grouped = u64::from(groups != 0) << GROUPS;
    codec::put(out, bits(&fields.map(|field| field.is_some())) | grouped);
    let (before, after) = fields.split_at(GROUPS);
    put_values(out, before.iter().flatten());
    if groups != 0 {
        out.push(groups as u8);
        for tier in sums.tiers.iter().filter(|tier| **tier != Tier::default()) {
            put_values(out, &tier.values());
        }
    }
    put_values(out, after.iter().flatten());
}

/// Counts are not negative. If a log ever says so, the cast still keeps the value.
fn put_values<'a>(out: &mut Vec<u8>, values: impl IntoIterator<Item = &'a i64>) {
    for value in values {
        codec::put(out, *value as u64);
    }
}

fn bits(set: &[bool]) -> u64 {
    set.iter()
        .rev()
        .fold(0, |bits, &set| bits << 1 | u64::from(set))
}

/// Calls `row(slot, profiles, sums)` in stored order, by slot and list. The references are valid
/// during the call only. Nothing is allocated per row. Fields that this version does not know are
/// skipped. After an error the rows seen so far must not be used. Data that was changed, cut off
/// or written for another row than `id` gives an error before the first call.
pub fn decode(id: EventId, data: &[u8], mut row: impl FnMut(u8, &[u32], &Sums)) -> Result<()> {
    let rows = seal(id)?.open(data).context("Damaged rollup")?;
    ensure!(!rows.is_empty(), "Damaged rollup");
    let mut reader = codec::Reader::new(rows);
    let mut profiles = Vec::new();
    let mut slot = 0;
    while !reader.is_empty() {
        slot += reader.count(SLOTS - 1);
        ensure!(slot < SLOTS, "Damaged rollup");
        read_profiles(&mut reader, &mut profiles)?;
        let sums = read_sums(&mut reader)?;
        reader.finish()?;
        row(slot as u8, &profiles, &sums);
    }
    reader.finish()
}

fn read_profiles(reader: &mut codec::Reader, profiles: &mut Vec<u32>) -> Result<()> {
    profiles.clear();
    loop {
        let value = reader.unsigned();
        let profile = u32::try_from(value >> 1)?;
        ensure!(
            profiles.last().is_none_or(|&last| last < profile),
            "Damaged rollup"
        );
        profiles.push(profile);
        if value & 1 == 0 {
            return Ok(());
        }
    }
}

fn read_sums(reader: &mut codec::Reader) -> Result<Sums> {
    let bits = reader.unsigned();
    let mut values = [0; FIELDS];
    let mut tiers = [Tier::default(); TIERS];
    let mut left = bits;
    while left != 0 {
        let bit = left.trailing_zeros() as usize;
        left &= left - 1;
        if bit == GROUPS {
            read_tiers(reader, &mut tiers)?;
        } else {
            let value = reader.unsigned() as i64;
            if let Some(field) = values.get_mut(bit) {
                *field = value;
            }
        }
    }
    Sums::from_fields(bits, &values, tiers)
}

fn read_tiers(reader: &mut codec::Reader, tiers: &mut [Tier]) -> Result<()> {
    let groups = usize::from(reader.byte());
    ensure!(groups >> tiers.len() == 0, "Damaged rollup");
    for (i, tier) in tiers.iter_mut().enumerate() {
        if groups >> i & 1 == 1 {
            for value in tier.values_mut() {
                *value = reader.unsigned() as i64;
            }
        }
    }
    Ok(())
}
