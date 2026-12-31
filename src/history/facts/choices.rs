//! Changes to shared preferences travel as ordinary records. A deletion
//! still wins over an older setting, and key revocation is permanent.
use super::{CHOICES, Change, Choice, Kind, SOUND, put_record};
use crate::infra::now;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
struct Decision {
    // A legacy label can be written by the owner too. It is not a hostname.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hostname: bool,
    at: i64,
    value: Value,
}
/// None for one that this version cannot read. It counts nowhere.
fn decision(key: &[u8], body: &[u8]) -> Option<Decision> {
    let (choice, subject) = key.split_first()?;
    let mut known = CHOICES.iter().map(|setting| setting.kind);
    let choice = known.find(|known| *known as u8 == *choice)?;
    let said: Decision = serde_json::from_slice(body).ok()?;
    check(choice, subject, &said.value, said.at).ok()?;
    Some(said)
}
pub(crate) fn readable(key: &[u8], body: &[u8]) -> bool {
    decision(key, body).is_some()
}
pub(crate) fn prefer(key: &[u8], incoming: &[u8], held: &[u8]) -> Result<bool> {
    if key.first() == Some(&(Choice::Removed as u8)) {
        return Ok(false);
    }
    let Some(incoming) = decision(key, incoming) else {
        return Ok(false);
    };
    Ok(decision(key, held).is_none_or(|held| incoming.at > held.at))
}
fn key(choice: Choice, subject: &[u8]) -> Vec<u8> {
    let mut key = Vec::with_capacity(subject.len() + 1);
    key.push(choice as u8);
    key.extend_from_slice(subject);
    key
}
pub(crate) struct Winner {
    pub subject: String,
    pub value: Value,
    pub at: i64,
    pub book: [u8; 16],
}

// Keep books in the outer loop so SQLite can seek by (book, kind, key).
const HELD: &str = "FROM book b CROSS JOIN record r ON r.book=b.id
    WHERE b.role IN(1,2,4) AND r.kind=?1 AND r.format=1 AND r.body IS NOT NULL";

fn latest_sql() -> String {
    format!(
        "SELECT r.body {HELD} AND r.key=?2 AND (?3 IS NULL OR b.uid=?3) AND {SOUND} ORDER BY b.uid"
    )
}

fn latest(db: &Connection, choice: Choice, subject: &[u8]) -> Result<Option<Decision>> {
    let mut q = db.prepare_cached(&latest_sql())?;
    let key = key(choice, subject);
    let owner = (choice == Choice::Name).then_some(subject);
    let mut rows = q.query(params![Kind::Choice as i64, key, owner])?;
    let mut current: Option<Decision> = None;
    while let Some(r) = rows.next()? {
        let Some(d) = decision(&key, r.get_ref(0)?.as_blob()?) else {
            continue;
        };
        if current.as_ref().is_none_or(|old| d.at > old.at) {
            current = Some(d);
        }
    }
    Ok(current)
}

/// Old versions allowed another computer to set a label. Only the history
/// owner can supply its hostname, including when a third computer relays it.
pub(crate) fn published_name(db: &Connection, uid: &[u8; 16]) -> Result<Option<String>> {
    Ok(latest(db, Choice::Name, uid)?
        .filter(|d| d.hostname)
        .and_then(|d| d.value.as_str().map(str::to_owned)))
}

pub(crate) fn read(db: &Connection, choice: Choice, subject: &[u8]) -> Result<Option<Value>> {
    Ok(latest(db, choice, subject)?.map(|d| d.value))
}
pub(crate) fn dated(
    db: &Connection,
    choice: Choice,
    subject: &[u8],
) -> Result<Option<(i64, Value)>> {
    Ok(latest(db, choice, subject)?.map(|d| (d.at, d.value)))
}

fn said_sql() -> String {
    format!(
        "SELECT r.key,r.body,b.uid {HELD} AND r.key>=?2 AND r.key<?3 AND {SOUND}
         ORDER BY r.key,b.uid"
    )
}

/// What every computer said about each subject, the one that counts first. Only for the choices whose
/// subject is text.
pub(crate) fn said(db: &Connection, choice: Choice) -> Result<Vec<Vec<Winner>>> {
    let mut q = db.prepare_cached(&said_sql())?;
    // The keys of one choice are neighbors in the index of each book.
    let [first, next] = [choice as u8, choice as u8 + 1].map(|byte| [byte]);
    let mut rows = q.query(params![Kind::Choice as i64, first, next])?;
    let mut all: Vec<Vec<Winner>> = Vec::new();
    while let Some(row) = rows.next()? {
        let key = row.get_ref(0)?.as_blob()?;
        let Some(Decision { at, value, .. }) = decision(key, row.get_ref(1)?.as_blob()?) else {
            continue;
        };
        let subject = std::str::from_utf8(&key[1..])?.to_owned();
        let book = row.get(2)?;
        if all.last().is_none_or(|group| group[0].subject != subject) {
            all.push(Vec::new());
        }
        let group = all.last_mut().context("No subject")?;
        // The identifiers ascend, so the smaller one keeps its place at the same time.
        let place = group.partition_point(|other| other.at >= at);
        group.insert(
            place,
            Winner {
                subject,
                value,
                at,
                book,
            },
        );
    }
    Ok(all)
}

pub(crate) fn values(db: &Connection, choice: Choice) -> Result<Vec<Winner>> {
    let all = said(db, choice)?.into_iter();
    Ok(all.filter_map(|group| group.into_iter().next()).collect())
}

/// Order after all known choices, including peers with faster clocks. An empty value deletes.
/// Return false if unchanged.
pub(crate) fn decide(
    db: &Connection,
    choice: Choice,
    subject: &[u8],
    value: Value,
) -> Result<bool> {
    let at = match latest(db, choice, subject)? {
        None if value.is_null() => return Ok(false),
        None => now(),
        Some(last) => now().max(last.at + 1),
    };
    save(db, choice, subject, value, at)
}

pub(crate) fn save(
    db: &Connection,
    choice: Choice,
    subject: &[u8],
    value: Value,
    at: i64,
) -> Result<bool> {
    ensure!(!db.is_autocommit(), "Decision requires a transaction");
    check(choice, subject, &value, at)?;
    if let Some(d) = latest(db, choice, subject)?
        && (choice == Choice::Removed
            || d.at > at
            || (d.value == value && (choice != Choice::Name || d.hostname)))
    {
        return Ok(false);
    }
    put(db, choice, subject, value, at)
}

fn check(choice: Choice, subject: &[u8], value: &Value, at: i64) -> Result<()> {
    ensure!(at >= 0 && subject.len() <= 4096, "Invalid shared setting");
    let text = || std::str::from_utf8(subject).is_ok_and(|subject| !subject.is_empty());
    match choice {
        Choice::Name => ensure!(
            subject.len() == 16
                && value
                    .as_str()
                    .is_some_and(crate::history::local::valid_name),
            "Invalid computer name"
        ),
        Choice::LiveWords => ensure!(
            subject.is_empty() && value.is_boolean(),
            "Invalid live text preference"
        ),
        Choice::Removed => ensure!(
            subject.len() == 16
                && serde_json::from_value::<[u8; 16]>(value["book"].clone()).is_ok()
                // Null: a new key replaced this one and the book goes on.
                && value
                    .get("until")
                    .is_some_and(|until| until.is_i64() || until.is_null()),
            "Invalid removal"
        ),
        Choice::Done => ensure!(
            text() && (value.is_i64() || value.is_null()),
            "Invalid completion mark"
        ),
        Choice::Price => ensure!(
            text() && (value.is_object() || value.is_null()),
            "Invalid price"
        ),
    }
    Ok(())
}

fn put(db: &Connection, choice: Choice, subject: &[u8], value: Value, at: i64) -> Result<bool> {
    Ok(put_record(
        db,
        &Change::new(
            Kind::Choice,
            key(choice, subject),
            0,
            serde_json::to_vec(&Decision {
                at,
                value,
                hostname: choice == Choice::Name,
            })?,
        ),
    )?
    .1)
}

