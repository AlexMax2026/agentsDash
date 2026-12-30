//! A self-contained event block. Source locations never leave the local machine.
use super::{end, field, take};
use crate::{
    activity::adapters::TurnStart,
    history::store::{
        self, Fact, Ids, Linked, Profile, Profiles, Session,
        codec::{Columns, Reader, Sparse, put, put_delta, put_signed},
        ids,
        segment::{
            TextTable, core_columns, core_tag, places, position, read_core, read_refs, refs_columns,
        },
    },
};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, HashMap};
use zstd::bulk::{Compressor, Decompressor};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Extra {
    pub began: Option<i64>,
    pub ended: Option<i64>,
    pub work: Option<u8>,
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Log {
    pub hash: [u8; 8],
    pub born: u64,
}

pub trait Catalog {
    fn log(&self, id: i64) -> Result<Log>;
    fn profile(&self, id: u32) -> Result<[u32; 10]>;
    fn text(&self, id: u32) -> Result<&str>;
}
pub trait Intern: Profiles {
    fn intern(&mut self, text: &str) -> Result<u32>;
}

pub type Cols = Vec<(u8, Vec<u8>)>;
pub fn columns(raw: &[u8]) -> Result<Cols> {
    Ok(borrowed(raw)?
        .into_iter()
        .map(|(tag, bytes)| (tag, bytes.to_vec()))
        .collect())
}
pub(crate) fn borrowed(raw: &[u8]) -> Result<Vec<(u8, &[u8])>> {
    let mut r = Reader::new(raw);
    let mut dir = vec![];
    let mut used = [false; 256];
    for _ in 0..r.count(256) {
        let tag = r.byte();
        ensure!(
            tag != 0 && !used[tag as usize],
            "Duplicate or invalid event column"
        );
        used[tag as usize] = true;
        let n = r.count(32 << 20);
        dir.push((tag, n));
    }
    let mut cols = Vec::with_capacity(dir.len());
    for (tag, n) in dir {
        cols.push((tag, r.take(n)));
    }
    end(&r)?;
    Ok(cols)
}
pub fn parts(body: &[u8]) -> Result<(&[u8], &[u8])> {
    let mut r = Reader::new(body);
    ensure!(r.byte() == 1, "Unsupported event format");
    let a = take(&mut r)?;
    let b = take(&mut r)?;
    end(&r)?;
    Ok((a, b))
}
pub fn key(session: &Session) -> Vec<u8> {
    let mut v = vec![session.app.number() as u8];
    field(&mut v, session.thread.as_bytes());
    v
}
pub fn event_key(session: &Session, day: u32, first: u32) -> Vec<u8> {
    let mut v = key(session);
    put(&mut v, day.into());
    put(&mut v, first.into());
    v
}
pub fn parse_key(key: &[u8]) -> Result<(u32, &str, u32, u32)> {
    let mut r = Reader::new(key);
    let app = r.number();
    let thread = std::str::from_utf8(take(&mut r)?)?;
    let day = r.number();
    let first = r.number();
    end(&r)?;
    ensure!(
        !thread.is_empty() && day <= 65535 && first as i64 <= ids::EventId::LAST,
        "Invalid event key"
    );
    Ok((app, thread, day, first))
}
pub struct Input<'a> {
    pub source: &'a dyn Catalog,
    pub session: &'a Session,
    pub ids: &'a Ids,
    pub facts: &'a [Fact],
    pub extra: &'a HashMap<u32, Extra>,
    pub local: bool,
}
pub struct Decoded {
    pub facts: Vec<Fact>,
    pub extra: HashMap<u32, Extra>,
    pub logs: Vec<Log>,
}
pub fn raw(cols: &Cols) -> Vec<u8> {
    let mut buf = vec![];
    append(&mut buf, cols);
    buf
}
pub(crate) fn append(buf: &mut Vec<u8>, cols: &[(u8, impl AsRef<[u8]>)]) {
    let used = || {
        cols.iter()
            .map(|(tag, v)| (*tag, v.as_ref()))
            .filter(|(_, v)| !v.is_empty())
    };
    buf.reserve(2 + used().map(|(_, v)| v.len() + 5).sum::<usize>());
    put(buf, used().count() as u64);
    for (tag, v) in used() {
        buf.push(tag);
        put(buf, v.len() as u64);
    }
    for (_, v) in used() {
        buf.extend_from_slice(v);
    }
}
/// The logs that the saved positions of a block name.
pub(crate) fn files(codec: &mut Codec, place: &[u8]) -> Result<Vec<i64>> {
    let raw = codec.unpack(place)?;
    let columns = borrowed(&raw)?;
    let mut found = Vec::new();
    if let Some((_, data)) = columns.iter().find(|column| column.0 == core_tag::FILE) {
        let mut reader = Reader::new(data);
        for _ in 0..reader.count(crate::history::BLOCK) {
            found.push(i64::from_le_bytes(reader.take(8).try_into()?));
        }
        reader.finish()?;
    }
    Ok(found)
}
pub struct Codec {
    zip: Compressor<'static>,
    unzip: Decompressor<'static>,
}
impl Codec {
    pub fn new() -> Result<Self> {
        Ok(Self {
            zip: Compressor::new(3)?,
            unzip: Decompressor::new()?,
        })
    }
    pub fn zip(&mut self, cols: &Cols) -> Result<Vec<u8>> {
        Ok(self.zip.compress(&raw(cols))?)
    }
    pub fn unpack(&mut self, slice: &[u8]) -> Result<Vec<u8>> {
        Ok(self.unzip.decompress(slice, super::decoded_size(slice)?)?)
    }

    pub fn encode(&mut self, input: Input<'_>) -> Result<(Vec<u8>, Vec<u8>)> {
        let Input {
            source: src,
            session: s,
            ids,
            facts,
            extra,
            local: want_place,
        } = input;
        ensure!(
            (1..=crate::history::BLOCK).contains(&facts.len()),
            "Invalid event count"
        );
        let day = ids::day(facts[0].time)?;
        ensure!(
            facts.is_sorted_by_key(|f| (f.time, f.seq))
                && facts.iter().all(|f| ids::day(f.time).ok() == Some(day)
                    && f.key < 1 << 56
                    && f.refs.iter().all(|&id| (id as usize) < ids.len())),
            "Invalid event group"
        );
        use core_tag::*;
        let mut texts = TextTable::new(ids);
        let turns: Vec<_> = facts
            .iter()
            .map(|f| texts.turn(f.refs[store::TURN]))
            .collect();
        let mut local = facts.to_vec();
        let mut names = vec![0u32];
        let mut profiles = Vec::new();
        let mut logs = Vec::new();
        let mut numbers = Vec::with_capacity(facts.len());
        let mut times = Sparse::default();
        let mut offsets = Sparse::default();
        let mut begin = Sparse::default();
        let mut end = Sparse::default();
        let mut work = Sparse::default();
        for (idx, f) in local.iter_mut().enumerate() {
            for name in [&mut f.label, &mut f.source_type, &mut f.evidence] {
                *name = position(&mut names, *name);
            }
            f.own = position(&mut profiles, f.own) + 1;
            f.linked = Linked::One(f.own);
            // Two local files can share a basename. Birth time is part of the hint.
            let log = src.log(f.file)?;
            numbers.push(position(&mut logs, log));
            f.file = i64::from_le_bytes(log.hash);
            if let Some(start) = &f.turn_start {
                put_delta(times.at(idx), f.time, start.time);
                let p = offsets.at(idx);
                put(p, start.line);
                put(p, start.pos);
            }
            if let Some(e) = extra.get(&f.seq) {
                {
                    if let Some(t) = e.began {
                        put_signed(begin.at(idx), t);
                    }
                    if let Some(t) = e.ended {
                        put_signed(end.at(idx), t);
                    }
                }
                if let Some(kind) = e.work {
                    ensure!(kind & 7 <= 5 && kind < 16, "Invalid work type");
                    work.at(idx).push(kind);
                }
            }
        }
        let mut lut = vec![];
        put(&mut lut, profiles.len() as u64);
        for profile in profiles {
            for id in src.profile(profile)? {
                put(&mut lut, position(&mut names, id).into());
            }
        }
        let mut dict = vec![];
        for id in names.into_iter().skip(1) {
            field(&mut dict, src.text(id)?.as_bytes());
        }
        let mut born = vec![];
        let mut hints = vec![];
        put(&mut hints, logs.len() as u64);
        for log in logs {
            hints.extend(log.hash);
            put(&mut born, log.born);
        }
        store::codec::put_runs(&mut hints, numbers);
        let mut a = core_columns(ids::day(facts[0].time)?, &local, &turns);
        a.iter_mut()
            .find(|c| c.0 == FILE)
            .context("Missing log column")?
            .1 = hints;
        a.retain(|(tag, _)| {
            !matches!(
                *tag,
                SPEED | ANCHOR_DAY | ANCHOR_SEQ | CLASS | LINE | POS | OWN | TURN_START
            )
        });
        a.iter_mut().find(|c| c.0 == LINKED).unwrap().0 = OWN;
        a.extend([
            (TURN_START, times.into_bytes()),
            (30, begin.into_bytes()),
            (31, end.into_bytes()),
            (32, work.into_bytes()),
            (33, dict),
            (34, lut),
            (35, born),
        ]);
        let mut body = vec![1];
        field(&mut body, &self.zip(&a)?);
        field(&mut body, &self.zip(&refs_columns(s, facts, texts))?);
        let (file, pos, line) = places(facts);
        let place = if want_place {
            self.zip(&vec![
                (FILE, file),
                (POS, pos),
                (LINE, line),
                (TURN_START, offsets.into_bytes()),
            ])?
        } else {
            vec![]
        };
        Ok((body, place))
    }

    /// Only what the log said about the parts of answers and the work of calls, with the time and the
    /// number of each event. A page needs it for hours of events, so nothing else is decoded.
    pub(crate) fn hints(
        &mut self,
        body: &[u8],
        mut each: impl FnMut(i64, u32, Extra),
    ) -> Result<()> {
        let raw = self.unpack(parts(body)?.0)?;
        borrowed(&raw)?;
        let map = Columns::new(&raw)?;
        let mut found = BTreeMap::<usize, Extra>::new();
        let mut time = map.get(core_tag::TIME);
        let rows = time.count(crate::history::BLOCK);
        for tag in [30, 31, 32] {
            let mut column = map.get(tag);
            column.sparse(rows, |row, v| {
                let e = found.entry(row).or_default();
                match tag {
                    30 => e.began = Some(v.signed()),
                    31 => e.ended = Some(v.signed()),
                    _ => e.work = Some(v.byte()),
                }
            });
            end(&column)?;
        }
        let mut seq = map.get(core_tag::SEQ);
        let (mut at, mut next) = (time.signed(), 0);
        for row in 0..rows {
            if row > 0 {
                at = at.wrapping_add(time.unsigned() as i64);
            }
            let number = seq.delta(next);
            next = number.wrapping_add(1);
            if let Some(extra) = found.get(&row) {
                each(at, number.try_into()?, *extra);
            }
        }
        end(&time)?;
        end(&seq)
    }
    pub fn repack(&mut self, core: &Cols, refs: &Cols) -> Result<Vec<u8>> {
        let mut body = vec![1];
        field(&mut body, &self.zip(core)?);
        field(&mut body, &self.zip(refs)?);
        Ok(body)
    }
    pub fn core(
        &mut self,
        body: &[u8],
        place: Option<&[u8]>,
        s: &Session,
        day: u32,
        dict: &mut dyn Intern,
    ) -> Result<Decoded> {
        use core_tag::*;
        let mut cols = columns(&self.unpack(parts(body)?.0)?)?;
        for tag in [TIME, KIND, SEQ, OWN, 34] {
            ensure!(
                cols.iter().any(|(t, _)| *t == tag),
                "Required event column missing"
            );
        }
        ensure!(
            cols.iter().all(|(t, _)| !matches!(
                *t,
                LINKED | SPEED | ANCHOR_DAY | ANCHOR_SEQ | CLASS | POS | LINE
            )),
            "Unexpected derived column"
        );
        let mut names = vec![0];
        let mut profiles = vec![0];
        let mut logs = vec![];
        let get = |tag| {
            cols.iter()
                .find(|(t, _)| *t == tag)
                .map(|(_, v)| v.as_slice())
                .unwrap_or_default()
        };
        let mut r = Reader::new(get(33));
        while !r.is_empty() {
            ensure!(names.len() <= 1 << 20, "Oversized event dictionary");
            names.push(dict.intern(std::str::from_utf8(take(&mut r)?)?)?);
        }
        end(&r)?;
        let mut r = Reader::new(get(34));
        for _ in 0..r.count(65536) {
            let mut attr = [0; 10];
            for a in &mut attr {
                *a = *names
                    .get(r.number() as usize)
                    .context("Invalid profile name")?;
            }
            let [
                project,
                model,
                effort,
                requested,
                returned,
                observed,
                version,
                provider,
                fingerprint,
                window,
            ] = attr;
            profiles.push(dict.add(Profile {
                app: s.app.number(),
                project,
                model,
                effort,
                requested,
                returned,
                observed,
                version,
                provider,
                fingerprint,
                window,
            })?);
        }
        end(&r)?;
        let mut files = Reader::new(get(FILE));
        let mut born = Reader::new(get(35));
        if !files.is_empty() {
            for _ in 0..files.count(65536) {
                logs.push(Log {
                    hash: files.take(8).try_into()?,
                    born: born.unsigned(),
                });
            }
            files.finish()?;
        }
        end(&born)?;
        let times = get(TURN_START).to_vec();
        let mut offsets = vec![];
        cols.retain(|(t, _)| *t != TURN_START && (place.is_none() || *t != FILE));
        if let Some(data) = place {
            for (t, v) in columns(&self.unpack(data)?)? {
                match t {
                    FILE | LINE | POS => cols.push((t, v)),
                    TURN_START => offsets = v,
                    _ => {}
                }
            }
        }
        for (t, _) in &mut cols {
            if *t == OWN {
                *t = LINKED;
            }
        }
        let raw = raw(&cols);
        let map = Columns::new(&raw)?;
        let mut facts = vec![];
        read_core(&map, day, &mut facts)?;
        ensure!(!facts.is_empty(), "Empty event block");
        let mut r = Reader::new(&times);
        r.sparse(facts.len(), |i, r| {
            facts[i].turn_start = Some(Box::new(TurnStart {
                time: r.delta(facts[i].time),
                line: 0,
                pos: 0,
            }));
        });
        end(&r)?;
        let mut offsets = Reader::new(&offsets);
        offsets.sparse(facts.len(), |i, r| {
            if let Some(start) = &mut facts[i].turn_start {
                start.line = r.unsigned();
                start.pos = r.unsigned();
            } else {
                r.fail();
            }
        });
        end(&offsets)?;
        let mut extra = HashMap::<u32, Extra>::new();
        for tag in [30, 31, 32] {
            let mut r = map.get(tag);
            r.sparse(facts.len(), |i, v| {
                let e = extra.entry(facts[i].seq).or_default();
                match tag {
                    30 => e.began = Some(v.signed()),
                    31 => e.ended = Some(v.signed()),
                    _ => {
                        let work = v.byte();
                        if work >= 16 || work & 7 > 5 {
                            v.fail();
                        }
                        e.work = Some(work);
                    }
                }
            });
            end(&r)?;
        }
        for f in &mut facts {
            f.own = *profiles
                .get(f.own as usize)
                .context("Invalid event profile")?;
            ensure!(f.own != 0, "Missing event profile");
            f.linked = Linked::One(f.own);
            for name in [&mut f.label, &mut f.evidence, &mut f.source_type] {
                *name = *names.get(*name as usize).context("Invalid name number")?;
            }
        }
        Ok(Decoded { facts, extra, logs })
    }

    pub fn decode(
        &mut self,
        body: &[u8],
        place: Option<&[u8]>,
        s: &Session,
        day: u32,
        ids: &mut Ids,
        dict: &mut dyn Intern,
    ) -> Result<Decoded> {
        let mut block = self.core(body, place, s, day, dict)?;
        let raw = self.unpack(parts(body)?.1)?;
        borrowed(&raw)?;
        read_refs(&Columns::new(&raw)?, s, ids, &mut block.facts)?;
        Ok(block)
    }
}
