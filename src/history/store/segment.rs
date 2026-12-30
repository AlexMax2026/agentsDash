//! One segment: up to `SEGMENT` events of one session and one UTC day, stored by column. `core`
//! holds what reports scan, `refs` holds the third-party IDs.
//!
//! A column is left out when every row has the value that a missing column reads as: none, zero,
//! the event itself for the anchor, the linked profile for the own one. So a column that some
//! other version did not write reads as not recorded. Only time, kind, linked and arrival number
//! have no such value, and a segment without one of them is an error. So is an event whose key is
//! neither stored nor derived from its IDs. Unknown tags are ignored.
use super::{
    Anchor, CALL, Fact, Ids, Kind, Linked, ROOT_TURN, SEGMENT, SOURCE_SESSION, Session, TURN,
    codec::{
        Columns, Packer, Reader, Role, Seal, Sparse, Unpacker, put, put_delta, put_dictionary,
        put_optional, put_runs, put_signed,
    },
    ids::{self, EventId, KEY_BYTES, TextReader, TextWriter},
};
use crate::activity::adapters::{Author, Purpose, TurnStart, Usage};
use anyhow::{Context, Result, ensure};
use std::{collections::HashMap, mem};

/// Tags of `core`. They are on disk: append only, and a new meaning gets a new tag.
pub(crate) mod core_tag {
    pub const TIME: u8 = 1;
    pub const KIND: u8 = 2;
    pub const LINKED: u8 = 3;
    pub const BYTES: u8 = 4;
    pub const USAGE: u8 = 5;
    pub const FIRST_TOKEN: u8 = 6;
    pub const SPEED: u8 = 7;
    pub const ANCHOR_SEQ: u8 = 8;
    pub const ANCHOR_DAY: u8 = 9;
    pub const SEQ: u8 = 10;
    pub const LABEL: u8 = 11;
    pub const OWN: u8 = 12;
    pub const TURN: u8 = 13;
    pub const FILE: u8 = 14;
    pub const POS: u8 = 15;
    pub const LINE: u8 = 16;
    pub const SOURCE_TYPE: u8 = 17;
    pub const EVIDENCE: u8 = 18;
    pub const REPORTED_TOTAL: u8 = 19;
    pub const DURATION: u8 = 20;
    pub const EXIT: u8 = 21;
    pub const STARTED: u8 = 22;
    pub const TURN_START: u8 = 23;
    pub const BLOCKS: u8 = 24;
    pub const CLASS: u8 = 25;
    pub const PURPOSE: u8 = 26;
    pub const AUTHOR: u8 = 27;
    pub const WRITE_1H: u8 = 28;
    pub const UNFINISHED: u8 = 29;
}
/// Tags of `refs`, under the same rule.
mod refs_tag {
    pub const TURNS: u8 = 1;
    /// `ROOT_TURN`. The other fields of `Fact::refs` follow in their order.
    pub const FIRST_FIELD: u8 = 2;
    /// The first of the four text columns.
    pub const TEXT: u8 = 8;
    pub const KEYS: u8 = 12;
}

/// Stored by position, so append only.
const PURPOSES: [Purpose; 3] = [Purpose::Read, Purpose::Git, Purpose::Search];
/// Stored by position plus 1, so append only.
const AUTHORS: [Author; 4] = [Author::Person, Author::Agent, Author::Local, Author::Stop];
const CLASSES: u8 = 8;
/// The most events that a segment may have when it is read. It never shrinks, so it does not follow
/// `SEGMENT`, which only decides where new segments are cut.
const MAX_ROWS: usize = 65_536;

// The mask in front of the numbers of a response.
const INPUT: u8 = 1;
const OUTPUT: u8 = 1 << 1;
const READ: u8 = 1 << 2;
const WRITE: u8 = 1 << 3;
const REASONING: u8 = 1 << 4;
const TOTAL: u8 = 1 << 5;
/// The total is input plus output and not stored.
const SUMMED: u8 = 1 << 6;
/// The input is stored without the cache reads and writes that it includes.
const REDUCED: u8 = 1 << 7;

// Codes of a reference. A higher one is `KNOWN` plus the folded step from the text after the last
// referenced one.
const NONE: u64 = 0;
const SAME: u64 = 1;
const NEW: u64 = 2;
const KNOWN: u64 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    pub core: Vec<u8>,
    pub refs: Vec<u8>,
}

/// Packs events that all belong to `session` and to the day of `id` and are sorted by (time, seq).
/// Every field survives, including negative and extreme numbers. The same input gives the same
/// bytes. An empty slice and one above `SEGMENT` are errors.
///
/// `id` is the number of the segment's row. It stays when later events join the segment, so its
/// arrival number need not be one of `facts`.
pub fn encode(
    packer: &mut Packer,
    session: &Session,
    id: EventId,
    facts: &[Fact],
    ids: &Ids,
) -> Result<Packed> {
    check_session(session, id)?;
    check(id.day, facts)?;
    let mut texts = TextTable::new(ids);
    // The turns come first among the texts, so `core` can number them without `refs`.
    let turns: Vec<u32> = facts.iter().map(|f| texts.turn(f.refs[TURN])).collect();
    let core = packer.pack(seal(Role::Core, id)?, &core_columns(id.day, facts, &turns))?;
    let refs = packer.pack(seal(Role::Refs, id)?, &refs_columns(session, facts, texts))?;
    Ok(Packed { core, refs })
}

fn seal(role: Role, id: EventId) -> Result<Seal> {
    let id = id.pack()?;
    Ok(Seal { role, id })
}

/// The keys depend on the app and thread, so a segment must not be read with another session.
fn check_session(session: &Session, id: EventId) -> Result<()> {
    ensure!(
        session.id == id.session,
        "Segment {id:?} does not belong to session {}",
        session.id
    );
    Ok(())
}

fn check(day: u32, facts: &[Fact]) -> Result<()> {
    ensure!(
        (1..=SEGMENT).contains(&facts.len()),
        "A segment cannot hold {} events",
        facts.len()
    );
    ensure!(
        facts.is_sorted_by(|a, b| (a.time, a.seq) < (b.time, b.seq)),
        "The events of a segment are not sorted"
    );
    // The times in between follow from the order.
    for fact in [&facts[0], &facts[facts.len() - 1]] {
        ensure!(
            ids::day(fact.time)? == day,
            "Event {} is not on day {day}",
            fact.seq
        );
    }
    for fact in facts {
        let list = fact.linked.as_slice();
        ensure!(
            !list.is_empty()
                && list.is_sorted_by(|a, b| a < b)
                && matches!(fact.linked, Linked::One(_)) == (list.len() == 1),
            "Event {} has an invalid list of profiles",
            fact.seq
        );
        ensure!(
            fact.usage.is_some() == (fact.kind == Kind::Usage),
            "Event {} has usage without being a response, or the reverse",
            fact.seq
        );
        ensure!(
            fact.author.is_none() || fact.kind == Kind::Prompt,
            "Event {} has an author without being a prompt",
            fact.seq
        );
        ensure!(
            fact.class < CLASSES && fact.key >> (8 * KEY_BYTES) == 0,
            "Event {} has an invalid class or key",
            fact.seq
        );
    }
    Ok(())
}

pub(crate) fn core_columns(day: u32, facts: &[Fact], turns: &[u32]) -> Vec<(u8, Vec<u8>)> {
    use core_tag::*;
    let names = |name: fn(&Fact) -> u32| dictionary(&facts.iter().map(name).collect::<Vec<_>>());
    let anchor = |out: &mut Vec<u8>, f: &Fact| put_delta(out, f.seq.into(), f.anchor.seq.into());
    let (file, pos, line) = places(facts);
    let mut columns = vec![
        (TIME, times(facts)),
        (KIND, facts.iter().map(|f| f.kind.number()).collect()),
        (LINKED, linked(facts)),
        (BYTES, rows(facts, |out, f| put_optional(out, f.bytes))),
        (USAGE, usages(facts)),
        (ANCHOR_SEQ, rows(facts, anchor)),
        (SEQ, arrivals(facts)),
        (LABEL, names(|f| f.label)),
        (OWN, own(facts)),
        (TURN, runs(turns)),
        (FILE, file),
        (POS, pos),
        (LINE, line),
        (SOURCE_TYPE, names(|f| f.source_type)),
        (EVIDENCE, names(|f| f.evidence)),
        (CLASS, rows(facts, |out, f| out.push(f.class))),
    ];
    columns.extend(sparse_columns(day, facts));
    columns
}

fn sparse_columns(day: u32, facts: &[Fact]) -> [(u8, Vec<u8>); 13] {
    use core_tag::*;
    let mut first_token = Sparse::default();
    let mut speed = Sparse::default();
    let mut anchor_day = Sparse::default();
    let mut reported_total = Sparse::default();
    let mut duration = Sparse::default();
    let mut exit = Sparse::default();
    let mut started = Sparse::default();
    let mut turn_start = Sparse::default();
    let mut blocks = Sparse::default();
    let mut purpose = Sparse::default();
    let mut author = Sparse::default();
    let mut write_1h = Sparse::default();
    let mut unfinished = Sparse::default();
    for (row, f) in facts.iter().enumerate() {
        if let Some(ms) = f.first_token {
            put(first_token.at(row), ms as u64);
        }
        if let Some((tokens, ms)) = f.speed {
            let out = speed.at(row);
            put(out, tokens as u64);
            put(out, ms as u64);
        }
        if f.anchor.day != day {
            put_delta(anchor_day.at(row), day.into(), f.anchor.day.into());
        }
        if let Some(reported) = f.reported_total {
            reported_total.at(row).push(reported.into());
        }
        if let Some(ms) = f.duration {
            put(duration.at(row), ms as u64);
        }
        if let Some(code) = f.exit {
            put_signed(exit.at(row), code);
        }
        if let Some(time) = f.started {
            put_delta(started.at(row), f.time, time);
        }
        if let Some(start) = &f.turn_start {
            let out = turn_start.at(row);
            put_delta(out, f.time, start.time);
            put(out, start.line);
            put(out, start.pos);
        }
        if !f.blocks.is_empty() {
            let out = blocks.at(row);
            put(out, f.blocks.len() as u64);
            for size in &f.blocks {
                put(out, (*size).into());
            }
        }
        if let Some(number) = PURPOSES.iter().position(|p| Some(*p) == f.purpose) {
            purpose.at(row).push(number as u8);
        }
        if let Some(number) = AUTHORS.iter().position(|a| Some(*a) == f.author) {
            author.at(row).push(number as u8 + 1);
        }
        if let Some(usage) = &f.usage {
            if usage.write_1h != 0 {
                put(write_1h.at(row), usage.write_1h as u64);
            }
            if usage.unfinished {
                unfinished.at(row);
            }
        }
    }
    [
        (FIRST_TOKEN, first_token),
        (SPEED, speed),
        (ANCHOR_DAY, anchor_day),
        (REPORTED_TOTAL, reported_total),
        (DURATION, duration),
        (EXIT, exit),
        (STARTED, started),
        (TURN_START, turn_start),
        (BLOCKS, blocks),
        (PURPOSE, purpose),
        (AUTHOR, author),
        (WRITE_1H, write_1h),
        (UNFINISHED, unfinished),
    ]
    .map(|(tag, column)| (tag, column.into_bytes()))
}

fn rows(facts: &[Fact], mut write: impl FnMut(&mut Vec<u8>, &Fact)) -> Vec<u8> {
    let mut out = Vec::new();
    for fact in facts {
        write(&mut out, fact);
    }
    or_absent(out)
}
/// Only the number 0 is stored as a zero byte alone, so this works on varints as well.
fn or_absent(column: Vec<u8>) -> Vec<u8> {
    if column.iter().all(|byte| *byte == 0) {
        Vec::new()
    } else {
        column
    }
}
fn runs(values: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    if values.iter().any(|value| *value != 0) {
        put_runs(&mut out, values.iter().copied());
    }
    out
}
fn dictionary(values: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    if values.iter().any(|value| *value != 0) {
        put_dictionary(&mut out, values);
    }
    out
}
fn times(facts: &[Fact]) -> Vec<u8> {
    let mut out = Vec::new();
    put(&mut out, facts.len() as u64);
    put_signed(&mut out, facts[0].time);
    for pair in facts.windows(2) {
        put(&mut out, pair[1].time.wrapping_sub(pair[0].time) as u64);
    }
    out
}

fn arrivals(facts: &[Fact]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut expected = 0;
    for fact in facts {
        put_delta(&mut out, expected, fact.seq.into());
        expected = i64::from(fact.seq) + 1;
    }
    out
}

/// The distinct lists of profiles, then runs of positions among them.
pub(crate) fn linked(facts: &[Fact]) -> Vec<u8> {
    let mut lists: Vec<&Linked> = Vec::new();
    let mut numbers = Vec::with_capacity(facts.len());
    for fact in facts {
        numbers.push(position(&mut lists, &fact.linked));
    }
    let mut out = Vec::new();
    put(&mut out, lists.len() as u64);
    for list in lists {
        let list = list.as_slice();
        put(&mut out, list.len() as u64);
        let mut before = 0;
        for profile in list {
            put(&mut out, (profile - before).into());
            before = *profile;
        }
    }
    put_runs(&mut out, numbers);
    out
}

fn own(facts: &[Fact]) -> Vec<u8> {
    let mut out = Vec::new();
    if facts.iter().any(|f| f.linked != Linked::One(f.own)) {
        put_runs(&mut out, facts.iter().map(|f| f.own));
    }
    out
}

pub(crate) fn position<T: PartialEq>(list: &mut Vec<T>, value: T) -> u32 {
    let found = list.iter().rposition(|known| *known == value);
    found.unwrap_or_else(|| {
        list.push(value);
        list.len() - 1
    }) as u32
}

/// The columns for file, position and line. File numbers are random, so each is stored once.
/// Positions and lines are steps from the previous row of the same file.
pub(crate) fn places(facts: &[Fact]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut files = Vec::new();
    let mut last: Vec<(i64, i64)> = Vec::new();
    let mut numbers = Vec::with_capacity(facts.len());
    let (mut pos, mut line) = (Vec::new(), Vec::new());
    for fact in facts {
        let number = position(&mut files, fact.file);
        numbers.push(number);
        last.resize(files.len(), (0, 0));
        let last = &mut last[number as usize];
        put_delta(&mut pos, last.0, fact.pos);
        last.0 = fact.pos;
        match fact.line {
            None => put(&mut line, 0),
            Some(value) => {
                put(&mut line, fold(i64::from(value) - last.1) + 1);
                last.1 = value.into();
            }
        }
    }
    let mut file = Vec::new();
    put(&mut file, files.len() as u64);
    for number in files {
        file.extend_from_slice(&number.to_le_bytes());
    }
    put_runs(&mut file, numbers);
    (file, or_absent(pos), or_absent(line))
}

/// Zigzag, for a step that shares its number with other codes. The steps here are far from the
/// ends of `i64`.
fn fold(step: i64) -> u64 {
    ((step << 1) ^ (step >> 63)) as u64
}
fn unfold(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

fn usages(facts: &[Fact]) -> Vec<u8> {
    let mut out = Vec::new();
    for usage in facts.iter().filter_map(|f| f.usage.as_deref()) {
        put_usage(&mut out, usage);
    }
    out
}

fn put_usage(out: &mut Vec<u8>, usage: &Usage) {
    let uncached = usage.input.map(|input| input.wrapping_sub(cached(usage)));
    let reduced = uncached.is_some_and(|rest| rest >= 0);
    let summed = usage.total.is_some() && usage.total == sum(usage);
    let mut mask = 0;
    for (bit, set) in [
        (INPUT, usage.input.is_some()),
        (OUTPUT, usage.output.is_some()),
        (READ, usage.read.is_some()),
        (WRITE, usage.write.is_some()),
        (REASONING, usage.reasoning.is_some()),
        (TOTAL, usage.total.is_some()),
        (SUMMED, summed),
        (REDUCED, reduced),
    ] {
        if set {
            mask |= bit;
        }
    }
    out.push(mask);
    let input = if reduced { uncached } else { usage.input };
    let total = usage.total.filter(|_| !summed);
    for number in [
        input,
        usage.output,
        usage.read,
        usage.write,
        usage.reasoning,
        total,
    ]
    .into_iter()
    .flatten()
    {
        put(out, number as u64);
    }
}

fn cached(usage: &Usage) -> i64 {
    usage
        .read
        .unwrap_or(0)
        .wrapping_add(usage.write.unwrap_or(0))
}
fn sum(usage: &Usage) -> Option<i64> {
    Some(usage.input?.wrapping_add(usage.output?))
}

fn read_usage(column: &mut Reader) -> Usage {
    let mask = column.byte();
    let mut number = |bit: u8| (mask & bit != 0).then(|| column.unsigned() as i64);
    let mut usage = Usage {
        input: number(INPUT),
        output: number(OUTPUT),
        read: number(READ),
        write: number(WRITE),
        reasoning: number(REASONING),
        // The rest has columns of its own.
        ..Usage::default()
    };
    if mask & SUMMED == 0 {
        usage.total = number(TOTAL);
    }
    if mask & REDUCED != 0 {
        let cached = cached(&usage);
        usage.input = usage.input.map(|rest| rest.wrapping_add(cached));
    }
    if mask & SUMMED != 0 {
        usage.total = sum(&usage);
    }
    usage
}

/// The IDs of a segment while it is written, each stored once.
pub(crate) struct TextTable<'a> {
    ids: &'a Ids,
    /// Position among the texts by number in `ids`.
    positions: HashMap<u32, u32>,
    texts: TextWriter,
    turns: u32,
}
impl<'a> TextTable<'a> {
    pub(crate) fn new(ids: &'a Ids) -> Self {
        Self {
            ids,
            positions: HashMap::new(),
            texts: TextWriter::default(),
            turns: 0,
        }
    }
    fn len(&self) -> u32 {
        self.positions.len() as u32
    }
    fn add(&mut self, id: u32) -> u32 {
        let position = self.len();
        self.positions.insert(id, position);
        self.texts.push(self.ids.get(id));
        position
    }
    /// 0 for no turn, else its position plus 1. Call it before any other ID is added.
    pub(crate) fn turn(&mut self, id: u32) -> u32 {
        if id == 0 {
            return 0;
        }
        let known = self.positions.get(&id).copied();
        let position = known.unwrap_or_else(|| self.add(id));
        self.turns = self.len();
        position + 1
    }
}

pub(crate) fn refs_columns(
    session: &Session,
    facts: &[Fact],
    mut texts: TextTable,
) -> Vec<(u8, Vec<u8>)> {
    let mut turns = Vec::new();
    put(&mut turns, texts.turns.into());
    let mut columns = vec![(refs_tag::TURNS, or_absent(turns))];
    for field in ROOT_TURN..=SOURCE_SESSION {
        columns.push((field_tag(field), references(facts, field, &mut texts)));
    }
    let mut keys = Sparse::default();
    for (row, fact) in facts.iter().enumerate() {
        if derived(session, fact.kind, &fact.refs, texts.ids) != Some(fact.key) {
            keys.at(row)
                .extend_from_slice(&fact.key.to_be_bytes()[8 - KEY_BYTES..]);
        }
    }
    columns.push((refs_tag::KEYS, keys.into_bytes()));
    columns.extend(texts.texts.into_columns(refs_tag::TEXT));
    columns
}

fn field_tag(field: usize) -> u8 {
    refs_tag::FIRST_FIELD + (field - ROOT_TURN) as u8
}

fn derived(session: &Session, kind: Kind, refs: &[u32; 7], ids: &Ids) -> Option<u64> {
    let texts = refs.map(|id| ids.get(id));
    ids::derived(session.app, &session.thread, kind, &texts)
}

/// One code per row for one field of `Fact::refs`. The position of the column's first new text
/// comes first, so that a column can be read when another one is missing.
fn references(facts: &[Fact], field: usize, texts: &mut TextTable) -> Vec<u8> {
    let mut out = Vec::new();
    let mut last = i64::from(texts.len()) - 1;
    put(&mut out, texts.len().into());
    for id in facts.iter().map(|f| f.refs[field]) {
        if id == 0 {
            put(&mut out, NONE);
            continue;
        }
        let known = texts.positions.get(&id).copied();
        let position = i64::from(known.unwrap_or_else(|| texts.add(id)));
        let code = match known {
            None => NEW,
            Some(_) if position == last => SAME,
            Some(_) => KNOWN + fold(position - (last + 1)),
        };
        put(&mut out, code);
        last = position;
    }
    if facts.iter().all(|f| f.refs[field] == 0) {
        out.clear();
    }
    out
}

/// Calls `set(row, position)` for every reference that `references` stored.
fn read_references(column: &mut Reader, rows: usize, mut set: impl FnMut(usize, i64)) {
    if column.is_empty() {
        return;
    }
    let mut new = i64::from(column.number());
    let mut last = new - 1;
    for row in 0..rows {
        last = match column.unsigned() {
            NONE => continue,
            SAME => last,
            NEW => {
                new += 1;
                new - 1
            }
            code => last.wrapping_add(1).wrapping_add(unfold(code - KNOWN)),
        };
        set(row, last);
    }
}

/// The IDs of an open segment as numbers in the caller's `Ids`, by position.
struct Texts {
    numbers: Vec<u32>,
    recorded: bool,
}
impl Texts {
    fn read(columns: &Columns, ids: &mut Ids) -> Result<Self> {
        let mut reader = TextReader::new(columns, refs_tag::TEXT);
        let mut numbers = Vec::new();
        let mut text = String::new();
        while reader.next(&mut text)? {
            numbers.push(ids.intern(&text));
            text.clear();
        }
        Ok(Self {
            recorded: !numbers.is_empty(),
            numbers,
        })
    }
    fn get(&self, position: i64) -> Option<u32> {
        let position = usize::try_from(position).ok();
        let number = position.and_then(|p| self.numbers.get(p)).copied();
        number.or((!self.recorded).then_some(0))
    }
}

/// Appends every event of a segment to `out`, in stored order, and its IDs to `ids`. A caller that
/// loads a whole session passes the same two for each of its segments. On an error `out` keeps the
/// length it had. IDs that were already added stay. `id` is the number of the segment's row.
pub fn decode(
    unpacker: &mut Unpacker,
    session: &Session,
    id: EventId,
    core: &[u8],
    refs: &[u8],
    ids: &mut Ids,
    out: &mut Vec<Fact>,
) -> Result<()> {
    check_session(session, id)?;
    let start = out.len();
    let mut raw = Vec::new();
    let result = (|| {
        let columns = unpacker.unpack(seal(Role::Core, id)?, core, &mut raw)?;
        read_core(&columns, id.day, out)?;
        read_refs(
            &unpacker.unpack(seal(Role::Refs, id)?, refs, &mut raw)?,
            session,
            ids,
            &mut out[start..],
        )
    })();
    if result.is_err() {
        out.truncate(start);
    }
    result
}

pub(crate) fn read_core(columns: &Columns, day: u32, out: &mut Vec<Fact>) -> Result<()> {
    use core_tag::*;
    let mut scan = Scan::default();
    scan.fill(columns, day, Want::ALL)?;
    let lists: Vec<Linked> = (0..scan.lists() as u32)
        .filter_map(|list| Linked::new(scan.profiles(list).to_vec()))
        .collect();
    let start = out.len();
    let rows = scan.len();
    out.extend((0..rows).map(|row| Fact {
        seq: scan.seq[row],
        time: scan.time[row],
        key: 0,
        kind: scan.kind[row],
        class: scan.class[row],
        purpose: None,
        author: None,
        own: scan.own[row],
        linked: lists[scan.linked[row] as usize].clone(),
        anchor: scan.anchor[row],
        speed: None,
        label: scan.label[row],
        evidence: 0,
        source_type: 0,
        // The number within the segment until `read_refs` knows the text.
        refs: [scan.turn[row], 0, 0, 0, 0, 0, 0],
        file: scan.file[row],
        pos: scan.pos[row],
        line: None,
        bytes: scan.bytes[row],
        duration: None,
        first_token: None,
        exit: None,
        started: None,
        turn_start: None,
        reported_total: None,
        blocks: Box::default(),
        usage: None,
    }));
    let facts = &mut out[start..];
    for (row, usage) in scan.usage.drain(..) {
        facts[row as usize].usage = Some(Box::new(usage));
    }
    for &(row, ms) in &scan.first_token {
        facts[row as usize].first_token = Some(ms);
    }
    for &(row, tokens, ms) in &scan.speed {
        facts[row as usize].speed = Some((tokens, ms));
    }
    for &(row, purpose) in &scan.purpose {
        facts[row as usize].purpose = Some(purpose);
    }
    for &(row, author) in &scan.author {
        facts[row as usize].author = Some(author);
    }

    let mut column = columns.get(LINE);
    if !column.is_empty() && !scan.places.is_empty() {
        scan.last.fill(0);
        for (fact, place) in facts.iter_mut().zip(&scan.places) {
            let last = &mut scan.last[*place as usize];
            if let Some(step) = column.unsigned().checked_sub(1) {
                *last = last.wrapping_add(unfold(step));
                fact.line = Some(u32::try_from(*last).context("Damaged column")?);
            }
        }
    }
    column.finish()?;

    let mut names = Vec::new();
    for (tag, set) in [
        (
            SOURCE_TYPE,
            (|f, name| f.source_type = name) as fn(&mut Fact, u32),
        ),
        (EVIDENCE, |f, name| f.evidence = name),
    ] {
        let mut column = columns.get(tag);
        column.dictionary(rows, &mut names);
        column.finish()?;
        for (fact, name) in facts.iter_mut().zip(&names) {
            set(fact, *name);
        }
    }

    let mut each = |tag: u8, set: fn(&mut Fact, &mut Reader)| {
        let mut column = columns.get(tag);
        column.sparse(rows, |row, value| set(&mut facts[row], value));
        column.finish()
    };
    each(REPORTED_TOTAL, |f, v| {
        f.reported_total = Some(v.byte() != 0)
    })?;
    each(DURATION, |f, v| f.duration = Some(v.unsigned() as i64))?;
    each(EXIT, |f, v| f.exit = Some(v.signed()))?;
    each(STARTED, |f, v| f.started = Some(v.delta(f.time)))?;
    each(TURN_START, |f, v| {
        f.turn_start = Some(Box::new(TurnStart {
            time: v.delta(f.time),
            line: v.unsigned(),
            pos: v.unsigned(),
        }));
    })?;
    each(BLOCKS, |f, v| f.blocks = read_list(v).into())
}

/// A count and as many numbers. The count is not trusted with memory.
fn read_list(column: &mut Reader) -> Vec<u32> {
    let count = column.count(u32::MAX as usize);
    let mut list = Vec::new();
    for _ in 0..count {
        if column.is_empty() {
            column.fail();
            break;
        }
        list.push(column.number());
    }
    list
}

pub(crate) fn read_refs(
    columns: &Columns,
    session: &Session,
    ids: &mut Ids,
    facts: &mut [Fact],
) -> Result<()> {
    let texts = Texts::read(columns, ids)?;
    let mut turns = columns.get(refs_tag::TURNS);
    let recorded = !turns.is_empty();
    let turns = if recorded { turns.number() } else { 0 };
    for fact in facts.iter_mut() {
        let turn = mem::take(&mut fact.refs[TURN]);
        if recorded && turn > 0 {
            ensure!(turn <= turns, "Damaged turn number");
            let id = texts.get(i64::from(turn) - 1);
            fact.refs[TURN] = id.context("Damaged turn number")?;
        }
    }
    for field in ROOT_TURN..=SOURCE_SESSION {
        let mut column = columns.get(field_tag(field));
        let mut valid = true;
        read_references(&mut column, facts.len(), |row, position| {
            match texts.get(position) {
                Some(id) => facts[row].refs[field] = id,
                None => valid = false,
            }
        });
        column.finish()?;
        ensure!(valid, "Damaged reference");
    }

    let mut stored = vec![None; facts.len()];
    let mut keys = columns.get(refs_tag::KEYS);
    keys.sparse(facts.len(), |row, column| {
        let bytes = column.take(KEY_BYTES).iter();
        stored[row] = Some(bytes.fold(0, |key, byte| key << 8 | u64::from(*byte)));
    });
    keys.finish()?;
    for (fact, stored) in facts.iter_mut().zip(stored) {
        let key = stored.or_else(|| derived(session, fact.kind, &fact.refs, ids));
        fact.key = key.with_context(|| format!("Event {} has no key", fact.seq))?;
    }
    Ok(())
}

/// The call of each event of a segment as a number in `ids`, 0 without one. It adds no other ID.
/// `rows` is the number of events, which the `core` block tells.
pub fn calls(
    unpacker: &mut Unpacker,
    id: EventId,
    refs: &[u8],
    rows: usize,
    ids: &mut Ids,
) -> Result<Vec<u32>> {
    let mut raw = Vec::new();
    let columns = unpacker.unpack(seal(Role::Refs, id)?, refs, &mut raw)?;
    let mut reader = TextReader::new(&columns, refs_tag::TEXT);
    let mut text = String::new();
    let mut ends = Vec::new();
    while reader.next(&mut text)? {
        ends.push(text.len());
    }
    let mut numbers = vec![None; ends.len()];
    let mut calls = vec![0; rows];
    let mut valid = true;
    let mut column = columns.get(field_tag(CALL));
    read_references(&mut column, rows, |row, position| {
        let position = usize::try_from(position).unwrap_or(usize::MAX);
        match numbers.get_mut(position) {
            Some(number) => {
                let start = position.checked_sub(1).map_or(0, |before| ends[before]);
                let known = || ids.intern(&text[start..ends[position]]);
                calls[row] = *number.get_or_insert_with(known);
            }
            // Without any text, every ID reads as empty.
            None => valid &= ends.is_empty(),
        }
    });
    column.finish()?;
    ensure!(valid, "Damaged reference");
    Ok(calls)
}

/// Replaces `out` with every ID of the segment, one per line, for a substring search. The event
/// keys are not included.
pub fn texts(unpacker: &mut Unpacker, id: EventId, refs: &[u8], out: &mut String) -> Result<()> {
    out.clear();
    let mut raw = Vec::new();
    let columns = unpacker.unpack(seal(Role::Refs, id)?, refs, &mut raw)?;
    let mut reader = TextReader::new(&columns, refs_tag::TEXT);
    while reader.next(out)? {
        out.push('\n');
    }
    Ok(())
}

mod scan;
pub use scan::{Scan, Want};
