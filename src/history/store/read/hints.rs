//! What the reader of the logs kept about answers and calls besides their events: how long before its
//! event the model began and ended a part, and what kind of work a call is. It is all that a time axis
//! knows of a session on another computer.
use super::{Snapshot, days};
use crate::{
    history::store::codec::Reader,
    history::{
        derive::{session::header, span},
        facts::{
            self, Kind,
            events::{self, Codec, Extra},
        },
    },
};
use anyhow::Result;
use rusqlite::params;
use std::collections::HashMap;

/// By the time of the event and its number in the snapshot. A copy with other numbers than its
/// computer gave has no hints rather than those of another event.
pub(crate) type Hints = HashMap<(i64, u32), Extra>;

impl Snapshot {
    pub(crate) fn hints(&self, session: u32, range: [i64; 2]) -> Result<Hints> {
        let mut found = Hints::new();
        let days = days(range);
        let books = match &self.books {
            Some(books) => books.shares(&self.db, session)?,
            None => vec![(1, 0)],
        };
        let mut codec = Codec::new()?;
        let [first, end] = span(&header(&self.db, session)?)?;
        let mut records = self.db.prepare_cached(
            "SELECT key,body FROM main.record
             WHERE book=? AND kind=? AND key>=? AND key<? AND body IS NOT NULL",
        )?;
        let mut journal = self.db.prepare_cached(
            "SELECT day,payload FROM main.pending WHERE book=? AND session=? ORDER BY id",
        )?;
        for (book, share) in books {
            // The reader of the events has already counted a block as lost that cannot be read.
            let mut add = |body: &[u8]| {
                let _ = codec.hints(body, |time, seq, extra| {
                    found.insert((time, share + seq), extra);
                });
            };
            let mut rows = records.query(params![book, Kind::Events as i64, first, end])?;
            while let Some(row) = rows.next()? {
                // A copy can have a key that this version cannot read.
                let Ok((.., day, _)) = events::parse_key(row.get_ref(0)?.as_blob()?) else {
                    continue;
                };
                if days.contains(&day) {
                    add(row.get_ref(1)?.as_blob()?);
                }
            }
            let mut rows = journal.query([book, i64::from(session)])?;
            while let Some(row) = rows.next()? {
                if !days.contains(&row.get(0)?) {
                    continue;
                }
                let mut input = Reader::new(row.get_ref(1)?.as_blob()?);
                for _ in 0..input.count(65536) {
                    input.unsigned();
                    input.number();
                }
                let body = facts::take(&mut input)?;
                if !body.is_empty() {
                    add(body);
                }
            }
        }
        Ok(found)
    }
}
