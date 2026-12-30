//! The library as records, and what of it never leaves this computer.
//!
//! ```text
//!              encode                                      restore
//! ledger ──────┬────► record: evaluation, reference ───────┬────► ledger in memory
//! (SQL)        └────► here.sqlite3: jobs, previews, answers ┘      the same SQL for every reader
//! ```
//!
//! Every change is saved in here.sqlite3 first, in one durable transaction
//! with the jobs. `evaluation/...` holds the records that the history does not have yet, and they win
//! over it. So a paid request is on disk before it is sent, a round and its job never disagree, and a
//! history that is restored from a backup cannot start a round again.
use super::*;
use crate::history::{
    Folder,
    facts::{self, Change, Dating, Fields, Kind, SOUND},
    local::{Local, put as set},
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) type Key = [u8; 16];

const UNSAVED: &str = "evaluation/";
const ORIGIN: &str = "evaluation.origin/";
/// How long evaluations are kept, and when that was last enforced.
pub(super) const DAYS: &str = "evaluation.days";
pub(super) const CLEANED: &str = "evaluation.cleaned";
/// The highest number of each table so far. A number is never given twice.
const NUMBERS: &str = "evaluation.numbers";

pub(super) const BUSY: &str =
    "SELECT EXISTS(SELECT 1 FROM jobs WHERE state IN ('Active','Paused','Cancelling'))";

pub(super) fn hex(key: &Key) -> String {
    format!("{:032x}", u128::from_be_bytes(*key))
}

/// What only this computer needs in a record. The numbers are those of its pages and commands.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Numbers {
    pub number: i64,
    pub job: i64,
    parent: i64,
    pruned: bool,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Measure {
    seq: i64,
    pub ts: Option<i64>,
    pub tokens: Option<i64>,
    pub usd: Option<f64>,
    pub sent: Option<i64>,
    pub received: Option<i64>,
}
#[derive(Serialize, Deserialize)]
struct Scored {
    id: i64,
    created: Option<i64>,
    report: Value,
}
/// The usage of a quarter hour, in the column order of `usage_sums`.
pub(super) type Expired = (i64, String, i64, i64, i64, i64, f64, i64, i64, i64);

#[derive(Serialize, Deserialize)]
struct Reference {
    scope: Option<String>,
    model: Option<String>,
    source: Option<Key>,
    holdout: Option<Key>,
    created: Option<i64>,
    trusted: bool,
    threshold: Option<f64>,
    calibration: Option<f64>,
    profile: Value,
    /// Its own number, and those of the two runs.
    numbers: [i64; 3],
}
#[derive(Serialize, Deserialize)]
struct Control {
    control: Key,
    report: Option<i64>,
    expected: Option<String>,
}

pub(super) mod field {
    pub const STARTED: u32 = 1;
    pub const SCOPE: u32 = 2;
    pub const MODEL: u32 = 3;
    pub const STATE: u32 = 4;
    pub const PAID: u32 = 5;
    pub const PARENT: u32 = 6;
    pub const CONFIG: u32 = 7;
    pub const COUNT: u32 = 8;
    pub const SAMPLES: u32 = 9;
    pub const MEASURES: u32 = 10;
    pub const FINISHED: u32 = 11;
    pub const PROFILE: u32 = 12;
    pub const REPORTS: u32 = 13;
    pub const SUMMARY: u32 = 14;
    pub const NUMBERS: u32 = 15;
}

pub(super) struct Run {
    pub change: Change,
    pub control: Option<Change>,
    /// By question: the short answer, and the sealed sequence of an open round.
    pub answers: Vec<(i64, Option<String>, Option<Vec<u8>>)>,
    /// The address can hold credentials.
    origin: Option<String>,
}

pub(super) fn control(run: &Key) -> Key {
    let mut hash = blake3::Hasher::new();
    hash.update(b"agentsDash control 1").update(run);
    hash.finalize().as_bytes()[..16].try_into().unwrap()
}

/// Tells the identity of a run by its number. None when nobody knows the run any more.
type Runs<'a> = &'a dyn Fn(i64) -> Result<Option<Key>>;

pub(super) fn run(db: &Connection, id: i64, own: Key, runs: Runs) -> Result<Run> {
    let mut fields = Fields::default();
    let (started, origin) = db.query_row(
        "SELECT started,finished,scope,model,state,job,parent,cfg,profile,pruned FROM runs WHERE id=?",
        [id],
        |r| {
            Ok((|| -> Result<_> {
                let started = r.get::<_, Option<i64>>(0)?.unwrap_or(0);
                fields.number(field::STARTED, started.try_into()?);
                if let Some(time) = r.get::<_, Option<i64>>(1)? {
                    fields.number(field::FINISHED, time.try_into()?);
                }
                for (tag, column) in [(field::SCOPE, 2), (field::MODEL, 3), (field::STATE, 4)] {
                    fields.set(tag, r.get::<_, Option<String>>(column)?.unwrap_or_default());
                }
                let numbers = Numbers {
                    number: id,
                    job: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                    parent: r.get::<_, Option<i64>>(6)?.unwrap_or(0),
                    pruned: r.get::<_, Option<bool>>(9)?.unwrap_or(false),
                };
                fields.number(field::PAID, u64::from(numbers.job > 0));
                if numbers.parent > 0
                    && let Some(parent) = runs(numbers.parent)?
                {
                    fields.set(field::PARENT, parent.to_vec());
                }
                fields.set(field::NUMBERS, serde_json::to_vec(&numbers)?);
                let mut origin = None;
                if let Some(text) = r.get::<_, Option<String>>(7)? {
                    let mut config: Value = serde_json::from_str(&text)?;
                    if let Some(address) = config.get_mut("origin") {
                        let address = std::mem::replace(address, json!(""));
                        origin = address.as_str().map(str::to_owned);
                    }
                    fields.set(field::CONFIG, serde_json::to_vec(&config)?);
                }
                if let Some(text) = r.get::<_, Option<String>>(8)? {
                    let profile: Value = serde_json::from_str(&text)?;
                    fields.set(field::PROFILE, serde_json::to_vec(&profile)?);
                }
                Ok((started, origin))
            })())
        },
    )??;
    // The same columns as in the library here. Without the address and the numbers.
    let page = "SELECT id FROM runs WHERE id=?1 AND cfg IS NOT NULL";
    if let Some(mut row) = library::history(db, page, [id])?.pop() {
        library::display_config(&mut row["config"])?;
        row["config"]["origin"] = json!("");
        row["job"] = json!(0);
        row["parent"] = json!(0);
        row.as_object_mut().context("Invalid summary")?.remove("id");
        fields.set(field::SUMMARY, serde_json::to_vec(&row)?);
    }

    let mut measures = Vec::new();
    let mut samples = Vec::new();
    let mut answers = Vec::new();
    let mut query = db.prepare_cached(
        "SELECT seq,data,ts,tokens,usd,sent,received FROM samples WHERE run=? ORDER BY seq",
    )?;
    let mut rows = query.query([id])?;
    while let Some(r) = rows.next()? {
        let seq = r.get(0)?;
        measures.push(Measure {
            seq,
            ts: r.get(2)?,
            tokens: r.get(3)?,
            usd: r.get(4)?,
            sent: r.get(5)?,
            received: r.get(6)?,
        });
        // Clearing the samples keeps what they used.
        let text = r.get_ref(1)?.as_str()?;
        if text == "{}" {
            samples.push(Value::Null);
            continue;
        }
        let mut sample: Sample = serde_json::from_str(text)?;
        let (brief, sealed) = (sample.detail.take(), sample.pending.take());
        if brief.is_some() || sealed.is_some() {
            answers.push((seq, brief, sealed));
        }
        let mut sample = serde_json::to_value(sample)?;
        if let Some(fields) = sample.as_object_mut() {
            fields.remove("detail");
        }
        samples.push(sample);
    }
    let answered = samples.iter().filter(|sample| !sample.is_null()).count();
    fields.number(field::COUNT, answered as u64);
    fields.set(field::SAMPLES, serde_json::to_vec(&samples)?);
    fields.set(field::MEASURES, serde_json::to_vec(&measures)?);

    let mut query = db.prepare_cached(
        "SELECT id,ts,report FROM reports WHERE run=? AND report IS NOT NULL ORDER BY id",
    )?;
    let reports = query
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?)))?
        .map(|row| {
            let (id, created, report) = row?;
            let report = serde_json::from_str(&report)?;
            Ok(Scored {
                id,
                created,
                report,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    fields.set(field::REPORTS, serde_json::to_vec(&reports)?);

    let label = db
        .prepare_cached("SELECT report,expected FROM controls WHERE run=?")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let control = label.map(|(report, expected)| -> Result<_> {
        let label = Control {
            control: own,
            report,
            expected,
        };
        let body = serde_json::to_vec(&label)?;
        Ok(Change::new(
            Kind::Reference,
            control(&own).to_vec(),
            0,
            body,
        ))
    });
    Ok(Run {
        change: Change::new(
            Kind::Evaluation,
            own.to_vec(),
            Dating::Timestamp.month(started)?,
            fields.encode(),
        ),
        control: control.transpose()?,
        answers,
        origin: origin.filter(|origin| !origin.is_empty()),
    })
}

pub(super) fn reference(db: &Connection, id: i64, own: Key, runs: Runs) -> Result<Change> {
    let body = db.query_row(
        "SELECT scope,model,source,holdout,created,trusted,threshold,calibration,profile FROM baselines WHERE id=?",
        [id],
        |r| {
            Ok((|| -> Result<_> {
                let number = |column| -> Result<Option<i64>> { Ok(r.get(column)?) };
                let (source, holdout) = (number(2)?, number(3)?);
                let profile: Option<String> = r.get(8)?;
                Ok(Reference {
                    scope: r.get(0)?,
                    model: r.get(1)?,
                    source: source.map(runs).transpose()?.flatten(),
                    holdout: holdout.map(runs).transpose()?.flatten(),
                    created: r.get(4)?,
                    trusted: r.get::<_, Option<bool>>(5)?.unwrap_or(false),
                    threshold: r.get(6)?,
                    calibration: r.get(7)?,
                    profile: serde_json::from_str(profile.as_deref().unwrap_or("null"))?,
                    numbers: [id, source.unwrap_or(0), holdout.unwrap_or(0)],
                })
            })())
        },
    )??;
    let body = serde_json::to_vec(&body)?;
    Ok(Change::new(Kind::Reference, own.to_vec(), 0, body))
}

/// A record that this computer has saved but the history may not have. Without a body it is gone.
pub(super) type Unsaved = BTreeMap<(i64, Vec<u8>), Change>;
/// The settings as they were read, which `settle` removes only while they are the same.
type Settings = Vec<(String, Vec<u8>)>;

fn unsaved(here: &Connection) -> Result<(Unsaved, Settings)> {
    let mut query = here.prepare("SELECT key,value FROM setting WHERE key>=? AND key<?")?;
    let raw = query
        .query_map(["evaluation/", "evaluation0"], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut all = Unsaved::new();
    for (name, value) in &raw {
        let name = name.strip_prefix(UNSAVED).context("Unexpected setting")?;
        let (kind, key) = name.split_once('/').context("Unexpected setting")?;
        let kind = Kind::try_from(kind.parse::<i64>()?)?;
        let key = u128::from_str_radix(key, 16)?.to_be_bytes().to_vec();
        let mut fields = Fields::decode(value)?;
        let mut number = |tag| -> Result<u64> {
            let value = fields.0.remove(&tag).context("Damaged evaluation")?;
            Ok(crate::history::store::codec::Reader::new(&value).unsigned())
        };
        let change = Change {
            kind,
            month: number(1)?.try_into()?,
            format: number(2)?.try_into()?,
            body: fields.0.remove(&3),
            key: key.clone(),
        };
        all.insert((kind as i64, key), change);
    }
    Ok((all, raw))
}

fn keep(here: &Connection, change: &Change) -> Result<()> {
    let key: Key = change.key.as_slice().try_into()?;
    let name = format!("{UNSAVED}{}/{}", change.kind as i64, hex(&key));
    let mut fields = Fields::default();
    fields.number(1, change.month.try_into()?);
    fields.number(2, change.format.into());
    if let Some(body) = &change.body {
        fields.set(3, body.clone());
    }
    here.prepare_cached("INSERT OR REPLACE INTO setting VALUES(?,?)")?
        .execute(params![name, fields.encode()])?;
    Ok(())
}

/// Evaluations and references of the books that `books` selects, as they stand now.
pub(super) fn all(
    history: &Connection,
    here: Option<&Connection>,
    books: &str,
) -> Result<Vec<(i64, Key, Change)>> {
    let mut newer = match here {
        Some(here) => unsaved(here)?.0,
        None => Unsaved::new(),
    };
    let mut query = history.prepare(&format!(
        "SELECT b.id,b.uid,r.kind,r.key,r.month,r.format,r.body FROM record r JOIN book b ON b.id=r.book
         WHERE {books} AND r.kind IN(8,9) AND {SOUND} ORDER BY b.uid,r.kind,r.key"
    ))?;
    let mut rows = query.query([])?;
    let mut all = Vec::new();
    while let Some(r) = rows.next()? {
        let (book, kind, key): (i64, i64, Vec<u8>) = (r.get(0)?, r.get(2)?, r.get(3)?);
        let saved = (book == 1).then(|| newer.remove(&(kind, key.clone())));
        let change = match saved.flatten() {
            Some(change) => change,
            None => Change {
                kind: kind.try_into()?,
                key,
                month: r.get(4)?,
                format: r.get(5)?,
                body: r.get(6)?,
            },
        };
        all.push((book, r.get(1)?, change));
    }
    let own: Key = history.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
    all.extend(newer.into_values().map(|change| (1, own, change)));
    all.retain(|(.., change)| change.body.is_some());
    Ok(all)
}

/// How much of the library a question needs. The jobs always come with it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Want {
    /// The rounds in progress.
    Open,
    /// Those of every job that is in progress or that could not finish.
    Jobs,
    All,
}

/// Numbers and identities of a ledger in memory, and what changed in it.
const WORKING: &str = "
    CREATE TABLE identity(kind INTEGER,number INTEGER,key BLOB NOT NULL,month INTEGER NOT NULL,
        PRIMARY KEY(kind,number)) STRICT, WITHOUT ROWID;
    CREATE TABLE spent(run INTEGER,key BLOB,month INTEGER,body BLOB) STRICT;
    CREATE TABLE touched(kind INTEGER,number INTEGER,PRIMARY KEY(kind,number)) STRICT, WITHOUT ROWID;
    CREATE TABLE dropped(key BLOB NOT NULL,month INTEGER NOT NULL) STRICT;";
const RUN: i64 = Kind::Evaluation as i64;
const REFERENCE: i64 = Kind::Reference as i64;
/// Only in `identity`, by the number of the run.
const LABEL: i64 = -1;
/// Jobs, previews and settings, which are few.
const LOCAL: i64 = 0;

fn follow_changes(db: &Connection) -> Result<()> {
    for (table, kind, number) in [
        ("runs", RUN, "id"),
        ("samples", RUN, "run"),
        ("reports", RUN, "run"),
        ("controls", RUN, "run"),
        ("baselines", REFERENCE, "id"),
        ("jobs", LOCAL, ""),
        ("previews", LOCAL, ""),
        ("preferences", LOCAL, ""),
    ] {
        for (event, row) in [("INSERT", "NEW."), ("UPDATE", "NEW."), ("DELETE", "OLD.")] {
            let number = if number.is_empty() {
                "0".to_owned()
            } else {
                format!("{row}{number}")
            };
            db.execute_batch(&format!(
                "CREATE TRIGGER {table}_{event} AFTER {event} ON {table}
                 BEGIN INSERT OR IGNORE INTO touched VALUES({kind},{number}); END"
            ))?;
        }
    }
    db.execute_batch(
        "CREATE TRIGGER forgotten AFTER DELETE ON spent WHEN OLD.key IS NOT NULL
         BEGIN INSERT INTO dropped VALUES(OLD.key,OLD.month); END",
    )?;
    Ok(())
}

/// The library of this computer. The settings come first: what is no longer in them, the history has.
pub(super) fn load(paths: &Paths, want: Want) -> Result<Connection> {
    personal::ready(paths)?;
    let folder = Folder::new(&paths.state)?;
    let here = personal::here(paths)?.map(|_| folder.local_db(false));
    let here = here.transpose()?.flatten();
    let history = folder.snapshot()?;
    let records = match &history {
        Some(history) => all(&history.db, here.as_ref(), "b.id=1")?,
        None => Vec::new(),
    };
    assemble(records, here.as_ref(), want)
}

/// The same for the evaluations of another computer. It has neither jobs nor answers.
pub(super) fn shared(history: &Connection, book: i64) -> Result<Connection> {
    assemble(
        all(history, None, &format!("b.id={book}"))?,
        None,
        Want::All,
    )
}

fn assemble(
    records: Vec<(i64, Key, Change)>,
    here: Option<&Connection>,
    want: Want,
) -> Result<Connection> {
    let db = crate::history::memory()?;
    db.execute_batch("PRAGMA foreign_keys=ON")?;
    create(&db)?;
    db.execute_batch(WORKING)?;
    let tx = db.unchecked_transaction()?;
    let mut jobs = BTreeSet::new();
    let mut highest = BTreeMap::<String, i64>::new();
    if let Some(here) = here {
        jobs = restore_local(here, &tx)?;
        highest = setting(here, NUMBERS)?.unwrap_or_default();
    }
    let mut runs = Vec::new();
    let mut references = Vec::new();
    let mut labels = Vec::new();
    for (.., change) in records {
        let key: Key = change.key.as_slice().try_into()?;
        let body = change.body.unwrap_or_default();
        match (change.kind, change.format) {
            (Kind::Evaluation, 1) => {
                let fields = Fields::decode(&body)?;
                let numbers: Numbers = parsed(&fields, field::NUMBERS)?.unwrap_or_default();
                let wanted = match want {
                    Want::Open => !fields.0.contains_key(&field::FINISHED),
                    Want::Jobs => jobs.contains(&numbers.job),
                    Want::All => true,
                };
                if wanted {
                    runs.push((numbers, key, change.month, fields));
                }
            }
            (Kind::Evaluation, 2) => {
                tx.prepare_cached("INSERT INTO spent(key,month) VALUES(?,?)")?
                    .execute(params![key, change.month])?;
            }
            (Kind::Reference, _) => {
                let value: Value = serde_json::from_slice(&body)?;
                if value.get("control").is_some() {
                    labels.push((key, serde_json::from_value::<Control>(value)?));
                } else {
                    references.push((key, serde_json::from_value::<Reference>(value)?));
                }
            }
            _ => bail!("Update agentsDash to read these evaluations."),
        }
    }
    // Every record has a number that only this computer gives. One that came back without it, or
    // with one that is taken, gets the next.
    let top = |table: &str, used: Option<i64>| highest.get(table).copied().max(used).unwrap_or(0);
    let mut next = top("runs", runs.iter().map(|(n, ..)| n.number).max());
    runs.sort_by_key(|(n, key, ..)| (n.number <= 0, n.number, *key));
    let mut numbers = HashMap::new();
    let mut taken = BTreeSet::new();
    for (n, key, ..) in &mut runs {
        if n.number <= 0 || !taken.insert(n.number) {
            next += 1;
            n.number = next;
        }
        numbers.insert(*key, n.number);
    }
    for (n, key, month, fields) in &runs {
        restore_run(&tx, here, n, key, fields, &numbers)?;
        identify(&tx, RUN, n.number, key, *month)?;
        let parent = fields.0.get(&field::PARENT);
        if let Some(parent) = parent.and_then(|key| Key::try_from(key.as_slice()).ok())
            && !numbers.contains_key(&parent)
        {
            identify(&tx, RUN, n.parent, &parent, 0)?;
        }
    }
    let mut next = top(
        "baselines",
        references.iter().map(|(_, r)| r.numbers[0]).max(),
    );
    references.sort_by_key(|(key, r)| (r.numbers[0] <= 0, r.numbers[0], *key));
    let mut taken = BTreeSet::new();
    for (key, r) in &mut references {
        if r.numbers[0] <= 0 || !taken.insert(r.numbers[0]) {
            next += 1;
            r.numbers[0] = next;
        }
        let mut runs = [None; 2];
        for (at, run) in [r.source, r.holdout].into_iter().enumerate() {
            let Some(run) = run else { continue };
            let number = numbers.get(&run).copied().unwrap_or(r.numbers[at + 1]);
            identify(&tx, RUN, number, &run, 0)?;
            runs[at] = Some(number);
        }
        tx.prepare_cached("INSERT INTO baselines(id,scope,model,source,holdout,created,trusted,threshold,calibration,profile) VALUES(?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![r.numbers[0],r.scope,r.model,runs[0],runs[1],r.created,r.trusted,r.threshold,r.calibration,
                (!r.profile.is_null()).then(|| r.profile.to_string())])?;
        identify(&tx, REFERENCE, r.numbers[0], key, 0)?;
    }
    for (key, label) in labels {
        if let Some(run) = numbers.get(&label.control) {
            tx.prepare_cached("INSERT INTO controls(run,report,expected) VALUES(?,?,?)")?
                .execute(params![run, label.report, label.expected])?;
            identify(&tx, LABEL, *run, &key, 0)?;
        }
    }
    continue_from(&tx, &highest)?;
    follow_changes(&tx)?;
    tx.commit()?;
    Ok(db)
}

fn identify(db: &Connection, kind: i64, number: i64, key: &Key, month: i64) -> Result<()> {
    db.prepare_cached("INSERT OR IGNORE INTO identity VALUES(?,?,?,?)")?
        .execute(params![kind, number, key, month])?;
    Ok(())
}

pub(super) fn parsed<T: serde::de::DeserializeOwned>(
    fields: &Fields,
    tag: u32,
) -> Result<Option<T>> {
    let value = fields
        .0
        .get(&tag)
        .map(|bytes| serde_json::from_slice(bytes));
    Ok(value.transpose()?)
}
pub(super) fn text(fields: &Fields, tag: u32) -> Result<Option<&str>> {
    let value = fields.0.get(&tag).filter(|bytes| !bytes.is_empty());
    let value = value.map(|bytes| std::str::from_utf8(bytes));
    Ok(value.transpose()?)
}
pub(super) fn number(fields: &Fields, tag: u32) -> Result<Option<i64>> {
    let Some(value) = fields.0.get(&tag) else {
        return Ok(None);
    };
    let mut reader = crate::history::store::codec::Reader::new(value);
    let number = reader.unsigned();
    facts::end(&reader)?;
    Ok(Some(number.try_into()?))
}

fn restore_run(
    db: &Connection,
    here: Option<&Connection>,
    n: &Numbers,
    key: &Key,
    fields: &Fields,
    numbers: &HashMap<Key, i64>,
) -> Result<()> {
    let id = hex(key);
    let mut config: Option<Value> = parsed(fields, field::CONFIG)?;
    let mut answers = BTreeMap::new();
    if let Some(here) = here {
        let origin: Option<String> = setting(here, &format!("{ORIGIN}{id}"))?;
        if let Some((config, origin)) = config.as_mut().zip(origin) {
            config["origin"] = json!(origin);
        }
        answers = held(here, &id)?;
    }
    let parent = fields.0.get(&field::PARENT);
    let parent = parent.and_then(|key| numbers.get(key.as_slice()).copied());
    db.prepare_cached("INSERT INTO runs(id,job,started,finished,cfg,scope,model,parent,state,profile,pruned) VALUES(?,?,?,?,?,?,?,?,?,?,?)")?
        .execute(params![
            n.number,
            n.job,
            number(fields, field::STARTED)?,
            number(fields, field::FINISHED)?,
            config.map(|config| config.to_string()),
            text(fields, field::SCOPE)?,
            text(fields, field::MODEL)?,
            parent.unwrap_or(n.parent),
            text(fields, field::STATE)?,
            parsed::<Value>(fields, field::PROFILE)?.map(|profile| profile.to_string()),
            n.pruned,
        ])?;
    let samples: Vec<Option<Sample>> = parsed(fields, field::SAMPLES)?.unwrap_or_default();
    let measures: Vec<Measure> = parsed(fields, field::MEASURES)?.unwrap_or_default();
    ensure!(samples.len() == measures.len(), "Damaged evaluation");
    for (sample, m) in samples.into_iter().zip(measures) {
        let data = match sample {
            Some(mut sample) => {
                if let Some((brief, sealed)) = answers.remove(&m.seq.to_string()) {
                    (sample.detail, sample.pending) = (brief, sealed);
                }
                encode(&sample)?
            }
            None => "{}".into(),
        };
        db.prepare_cached(
            "INSERT INTO samples(run,seq,data,ts,tokens,usd,sent,received) VALUES(?,?,?,?,?,?,?,?)",
        )?
        .execute(params![
            n.number, m.seq, data, m.ts, m.tokens, m.usd, m.sent, m.received
        ])?;
    }
    for scored in parsed::<Vec<Scored>>(fields, field::REPORTS)?.unwrap_or_default() {
        db.prepare_cached("INSERT INTO reports(id,run,ts,report) VALUES(?,?,?,?)")?
            .execute(params![
                scored.id,
                n.number,
                scored.created,
                scored.report.to_string()
            ])?;
    }
    Ok(())
}

type Answers = BTreeMap<String, (Option<String>, Option<Vec<u8>>)>;

fn held(here: &Connection, evaluation: &str) -> Result<Answers> {
    let mut query =
        here.prepare_cached("SELECT question,brief,sealed FROM answer WHERE evaluation=?")?;
    let rows = query.query_map([evaluation], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn setting<T: serde::de::DeserializeOwned>(
    here: &Connection,
    key: &str,
) -> Result<Option<T>> {
    let value: Option<Vec<u8>> = here
        .prepare_cached("SELECT value FROM setting WHERE key=?")?
        .query_row([key], |r| r.get(0))
        .optional()?;
    let value = value.map(|value| serde_json::from_slice(&value));
    Ok(value.transpose()?)
}

/// Returns the numbers of the jobs that a list shows.
fn restore_local(here: &Connection, db: &Connection) -> Result<BTreeSet<i64>> {
    let mut jobs = BTreeSet::new();
    let mut query = here.prepare(
        "SELECT id,configuration,sealed_key,state,expires,remaining,previous,reason,grader FROM job",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get_ref(0)?.as_str()?.parse()?;
        let config = std::str::from_utf8(r.get_ref(1)?.as_blob()?)?;
        db.prepare_cached("INSERT INTO jobs(id,cfg,key,state,due,left_count,parent,reason,scorer) VALUES(?,nullif(?,''),?,?,?,?,?,?,nullif(?,''))")?
            .execute(params![id,config,r.get::<_, Option<Vec<u8>>>(2)?,r.get::<_, String>(3)?,r.get::<_, Option<i64>>(4)?,
                r.get::<_, i64>(5)?,r.get::<_, Option<i64>>(6)?,r.get::<_, Option<String>>(7)?,r.get::<_, String>(8)?])?;
        if !matches!(r.get_ref(3)?.as_str()?, "Complete" | "Cancelled") {
            jobs.insert(id);
        }
    }
    let mut query = here.prepare("SELECT token,digest,expires FROM preview")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        db.prepare_cached("INSERT INTO previews(ticket,digest,expiry) VALUES(?,?,?)")?
            .execute(params![
                std::str::from_utf8(r.get_ref(0)?.as_blob()?)?,
                std::str::from_utf8(r.get_ref(1)?.as_blob()?)?,
                r.get::<_, i64>(2)?
            ])?;
    }
    let days: Option<i64> = setting(here, DAYS)?;
    let last: Option<i64> = setting(here, CLEANED)?;
    db.execute(
        "UPDATE preferences SET days=coalesce(?,days),last=coalesce(?,last) WHERE id=1",
        params![days, last],
    )?;
    Ok(jobs)
}

/// Jobs, previews and settings of a ledger. Jobs that it does not know stay.
pub(super) fn save_local(db: &Connection, here: &Connection) -> Result<()> {
    here.execute("DELETE FROM preview", [])?;
    let mut query =
        db.prepare("SELECT id,cfg,key,state,due,left_count,parent,reason,scorer FROM jobs")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let text = |column| -> Result<String> {
            Ok(r.get::<_, Option<String>>(column)?.unwrap_or_default())
        };
        here.prepare_cached("INSERT OR REPLACE INTO job VALUES(?,?,?,?,?,?,?,?,?)")?
            .execute(params![
                r.get::<_, i64>(0)?.to_string(),
                text(1)?.into_bytes(),
                r.get::<_, Option<Vec<u8>>>(2)?,
                text(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, Option<String>>(7)?,
                text(8)?
            ])?;
    }
    let mut query = db.prepare("SELECT ticket,digest,expiry FROM previews WHERE expiry>?")?;
    let mut rows = query.query([now()])?;
    while let Some(r) = rows.next()? {
        here.prepare_cached("INSERT INTO preview VALUES(?,?,?)")?
            .execute(params![
                r.get_ref(0)?.as_str()?.as_bytes(),
                r.get_ref(1)?.as_str()?.as_bytes(),
                r.get::<_, i64>(2)?
            ])?;
    }
    let (days, last): (i64, i64) =
        db.query_row("SELECT days,last FROM preferences WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    set(here, DAYS, &days)?;
    set(here, CLEANED, &last)
}

/// The highest numbers that a ledger has given.
pub(super) fn numbers(db: &Connection) -> Result<BTreeMap<String, i64>> {
    let mut query = db.prepare("SELECT name,seq FROM sqlite_sequence")?;
    let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub(super) fn save_numbers(here: &Connection, new: BTreeMap<String, i64>) -> Result<()> {
    let mut all: BTreeMap<String, i64> = setting(here, NUMBERS)?.unwrap_or_default();
    for (table, number) in new {
        let held = all.entry(table).or_default();
        *held = number.max(*held);
    }
    set(here, NUMBERS, &all)
}
/// Lets a ledger give only higher numbers.
pub(super) fn continue_from(db: &Connection, numbers: &BTreeMap<String, i64>) -> Result<()> {
    for (table, number) in numbers {
        db.execute(
            "INSERT INTO sqlite_sequence(name,seq) SELECT ?1,0
             WHERE NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name=?1)",
            [table],
        )?;
        db.execute(
            "UPDATE sqlite_sequence SET seq=max(seq,?2) WHERE name=?1",
            params![table, number],
        )?;
    }
    Ok(())
}
/// The numbers that a ledger of `load` or `shared` has for these evaluations.
pub(super) fn numbers_of<'a>(
    ledger: &Connection,
    keys: impl IntoIterator<Item = &'a Key>,
) -> Result<BTreeSet<i64>> {
    let mut found = BTreeSet::new();
    let mut query = ledger.prepare(
        "SELECT number FROM identity JOIN runs ON runs.id=number WHERE kind=? AND key=?",
    )?;
    for key in keys {
        found.extend(
            query
                .query_row(params![RUN, key], |r| r.get::<_, i64>(0))
                .optional()?,
        );
    }
    Ok(found)
}
/// What stays here of a run: its answers and the address that it asked.
pub(super) fn save_private(here: &Connection, key: &Key, run: Option<&Run>) -> Result<()> {
    let id = hex(key);
    let answers: Answers = run
        .iter()
        .flat_map(|run| &run.answers)
        .map(|(question, brief, sealed)| (question.to_string(), (brief.clone(), sealed.clone())))
        .collect();
    let old = held(here, &id)?;
    for question in old
        .keys()
        .filter(|question| !answers.contains_key(*question))
    {
        here.prepare_cached("DELETE FROM answer WHERE evaluation=? AND question=?")?
            .execute(params![id, question])?;
    }
    for (question, answer) in &answers {
        if old.get(question) != Some(answer) {
            here.prepare_cached("INSERT OR REPLACE INTO answer VALUES(?,?,?,?)")?
                .execute(params![id, question, answer.0, answer.1])?;
        }
    }
    let name = format!("{ORIGIN}{id}");
    match run.and_then(|run| run.origin.as_ref()) {
        Some(origin) => set(here, &name, origin),
        None => {
            here.execute("DELETE FROM setting WHERE key=?", [name])?;
            Ok(())
        }
    }
}

fn known(db: &Connection, kind: i64, number: i64) -> Result<Option<(Key, i64)>> {
    Ok(db
        .prepare_cached("SELECT key,month FROM identity WHERE kind=? AND number=?")?
        .query_row(params![kind, number], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}
/// The identity of a new record is random, so that it stays apart from one that a copy of this folder
/// makes with the same number.
fn identity(db: &Connection, kind: i64, number: i64) -> Result<Key> {
    if let Some((key, _)) = known(db, kind, number)? {
        return Ok(key);
    }
    let key = u128::from_str_radix(&secrets::id()?, 16)?.to_be_bytes();
    identify(db, kind, number, &key, 0)?;
    Ok(key)
}

/// Saves what changed in a ledger of `load`. After this it is on disk. Tells whether there are records
/// for the history.
pub(super) fn save(ledger: &Connection, here: &mut Local) -> Result<bool> {
    let mut query = ledger.prepare("SELECT kind,number FROM touched")?;
    let touched = query
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    let mut query = ledger.prepare("SELECT key,month FROM dropped")?;
    let dropped = query
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(Key, i64)>>>()?;
    if touched.is_empty() && dropped.is_empty() {
        return Ok(false);
    }
    let gone = |kind, key: Key, month| Change {
        kind,
        key: key.to_vec(),
        month,
        format: 1,
        body: None,
    };
    let mut changes = Vec::new();
    let tx = here.transaction()?;
    let runs = |number| Ok(known(ledger, RUN, number)?.map(|(key, _)| key));
    for (kind, number) in touched {
        let exists = |table| -> Result<bool> {
            let exists = format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?)");
            Ok(ledger.query_row(&exists, [number], |r| r.get(0))?)
        };
        match kind {
            LOCAL => {
                tx.execute("DELETE FROM job", [])?;
                save_local(ledger, &tx)?;
            }
            REFERENCE if exists("baselines")? => {
                let key = identity(ledger, REFERENCE, number)?;
                changes.push(reference(ledger, number, key, &runs)?);
            }
            REFERENCE => {
                if let Some((key, _)) = known(ledger, REFERENCE, number)? {
                    changes.push(gone(Kind::Reference, key, 0));
                }
            }
            _ => {
                let run = exists("runs")?
                    .then(|| run(ledger, number, identity(ledger, RUN, number)?, &runs))
                    .transpose()?;
                let before = known(ledger, RUN, number)?;
                let label = known(ledger, LABEL, number)?;
                match (run, before) {
                    (Some(run), _) => {
                        save_private(&tx, &identity(ledger, RUN, number)?, Some(&run))?;
                        changes.push(run.change);
                        match (run.control, label) {
                            (Some(control), _) => changes.push(control),
                            (None, Some((key, _))) => changes.push(gone(Kind::Reference, key, 0)),
                            (None, None) => (),
                        }
                    }
                    (None, Some((key, month))) => {
                        save_private(&tx, &key, None)?;
                        let spent: Option<Vec<u8>> = ledger
                            .query_row("SELECT body FROM spent WHERE run=?", [number], |r| r.get(0))
                            .optional()?;
                        let mut change = gone(Kind::Evaluation, key, month);
                        if spent.is_some() {
                            change = Change {
                                format: 2,
                                body: spent,
                                ..change
                            };
                        }
                        changes.push(change);
                        changes.extend(label.map(|(key, _)| gone(Kind::Reference, key, 0)));
                    }
                    (None, None) => (),
                }
            }
        }
    }
    changes.extend((dropped.into_iter()).map(|(key, month)| gone(Kind::Evaluation, key, month)));
    for change in &changes {
        keep(&tx, change)?;
    }
    save_numbers(&tx, numbers(ledger)?)?;
    tx.commit()?;
    Ok(!changes.is_empty())
}

/// In the history writer: gives the history what this computer has saved. An open round also stays in
/// here.sqlite3 until it ends.
pub(crate) fn settle(folder: &Folder, db: &Connection) -> Result<()> {
    let Some(here) = folder.local_db(false)? else {
        return Ok(());
    };
    let (changes, raw) = unsaved(&here)?;
    drop(here);
    let (mut news, mut trouble) = (false, None);
    let mut ended = Vec::new();
    for (change, row) in changes.values().zip(raw) {
        let tx = db.unchecked_transaction()?;
        match facts::put_record(&tx, change) {
            Ok((_, new)) => {
                tx.commit()?;
                news |= new;
                if !open(change)? {
                    ended.push(row);
                }
            }
            // It stays saved here, and the others need not wait for it.
            Err(error) => trouble = Some(error),
        }
    }
    if news || !ended.is_empty() {
        facts::sync(db)?;
    }
    if ended.is_empty() {
        return trouble.map_or(Ok(()), Err);
    }
    let mut here = folder.local()?;
    let tx = here.transaction()?;
    for (key, value) in ended {
        // It can have changed again meanwhile.
        tx.prepare_cached("DELETE FROM setting WHERE key=? AND value=?")?
            .execute(params![key, value])?;
    }
    tx.commit()?;
    trouble.map_or(Ok(()), Err)
}

fn open(change: &Change) -> Result<bool> {
    let body = change.body.as_ref();
    let Some(body) = body.filter(|_| change.kind == Kind::Evaluation && change.format == 1) else {
        return Ok(false);
    };
    Ok(!Fields::decode(body)?.0.contains_key(&field::FINISHED))
}

/// Turns the runs that ended before `cut` into their usage, each under its own identity. Imported
/// samples never count, and one without a time belongs to no day.
pub(super) fn retire(ledger: &Connection, expired: &str, cut: i64) -> Result<()> {
    let mut query = ledger.prepare(&format!("SELECT id FROM runs WHERE {expired}"))?;
    let runs = query
        .query_map([cut], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for run in runs {
        let mut query = ledger.prepare_cached(&format!(
            "WITH expired AS (SELECT ts,model,tokens,sent,received,usd,0 AS reserved
                FROM samples JOIN runs ON runs.id=run WHERE run=? AND job>0 AND ts IS NOT NULL)
             SELECT ts/{SLOT},coalesce(model,''),{TOTALS} FROM expired GROUP BY 1,2 ORDER BY 1,2"
        ))?;
        let usage = query
            .query_map([run], |r| r.try_into())?
            .collect::<rusqlite::Result<Vec<Expired>>>()?;
        ledger
            .prepare_cached("INSERT INTO spent(run,body) VALUES(?,?)")?
            .execute(params![run, serde_json::to_vec(&usage)?])?;
    }
    Ok(())
}
