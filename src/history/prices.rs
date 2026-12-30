//! What models cost, as shared records: one list for each provider, and every price of the user as a
//! choice.
use super::facts::{self, Change, Fields, Kind, SOUND};
use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::Value;

/// By provider: when its list was read, and the prices in it.
pub type Lists = serde_json::Map<String, Value>;

/// Puts lists in the place of those that this computer has read before.
pub fn keep(db: &Connection, lists: Lists) -> Result<()> {
    for (provider, mut list) in lists {
        // When a page was asked for matters only on this computer.
        if let Some(fields) = list.as_object_mut() {
            fields.remove("asked");
        }
        let mut fields = Fields::default();
        fields.set(1, serde_json::to_vec(&list)?);
        let change = Change::new(Kind::ListPrice, provider.into_bytes(), 0, fields.encode());
        facts::put_record(db, &change)?;
    }
    Ok(())
}

/// The lists that each computer has read.
pub(crate) fn lists(db: &Connection) -> Result<Vec<Lists>> {
    read(db, "b.role IN(1,2,4)")
}

fn read(db: &Connection, books: &str) -> Result<Vec<Lists>> {
    let mut query = db.prepare(&format!(
        "SELECT b.id,r.key,r.body FROM record r JOIN book b ON b.id=r.book
         WHERE {books} AND r.kind=? AND r.format=1 AND r.body IS NOT NULL
         AND {SOUND} ORDER BY b.uid,b.id,r.key"
    ))?;
    let mut rows = query.query([Kind::ListPrice as i64])?;
    let mut all: Vec<Lists> = Vec::new();
    let mut last = None;
    while let Some(row) = rows.next()? {
        let book: i64 = row.get(0)?;
        let read = || -> Result<(String, Value)> {
            let fields = Fields::decode(row.get_ref(2)?.as_blob()?)?;
            let list = serde_json::from_slice(fields.0.get(&1).context("Missing price list")?)?;
            let provider = std::str::from_utf8(row.get_ref(1)?.as_blob()?)?;
            Ok((provider.into(), list))
        };
        let (provider, list) = match read() {
            // One of a newer version.
            Err(_) if book != 1 => continue,
            read => read?,
        };
        if last.replace(book) != Some(book) {
            all.push(Lists::new());
        }
        if let Some(lists) = all.last_mut() {
            lists.insert(provider, list);
        }
    }
    Ok(all)
}
