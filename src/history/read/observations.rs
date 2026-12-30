//! What the clients said about their limits, as the tables that the Usage page reads.
use crate::{
    activity::adapters::App,
    history::{
        facts::{self, Fields, SOUND, end, take},
        store::codec::Reader,
    },
};
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

/// With `since` also the readings from the month of that time on.
pub(crate) fn for_book(
    snapshot: &crate::history::Snapshot,
    book: i64,
    schema: &str,
    since: Option<i64>,
    clock: &facts::clocks::Clock,
) -> Result<Connection> {
    let db = super::super::folder::memory()?;
    db.execute_batch(schema)?;
    let first = if since.is_some() {
        db.execute_batch("CREATE TEMP TABLE hourly(app,account,models,minutes,hour,body); CREATE TEMP TABLE correction(data BLOB)")?;
        facts::Kind::Limits
    } else {
        facts::Kind::Signin
    };
    if since.is_some() {
        db.execute(
            "INSERT INTO correction VALUES(?)",
            [serde_json::to_vec(clock)?],
        )?;
    }
    let mut q = snapshot.db.prepare(&format!(
        "SELECT r.kind,r.key,r.body FROM record r JOIN book b ON b.id=r.book
         WHERE r.book=? AND r.kind BETWEEN ? AND ? AND r.body IS NOT NULL
         AND r.format=1
         AND (r.kind<>? OR r.month>=?) AND {SOUND} ORDER BY r.kind,r.key"
    ))?;
    let mut rows = q.query(params![
        book,
        first as i64,
        facts::Kind::Account as i64,
        facts::Kind::Limits as i64,
        facts::Dating::Timestamp.month(since.unwrap_or(0))?
    ])?;
    let tx = db.unchecked_transaction()?;
    while let Some(r) = rows.next()? {
        let read = || -> Result<()> {
            let kind = facts::Kind::try_from(r.get::<_, i64>(0)?)?;
            let mut key = Reader::new(r.get_ref(1)?.as_blob()?);
            let app = App::from_number(key.number())
                .context("Unknown client")?
                .label();
            let body = r.get_ref(2)?.as_blob()?;
            match kind {
                facts::Kind::Limits => {
                    let account = std::str::from_utf8(take(&mut key)?)?;
                    let models = std::str::from_utf8(take(&mut key)?)?;
                    let minutes = key.unsigned() as i64;
                    let hour = key.unsigned() as i64;
                    end(&key)?;
                    tx.prepare_cached("INSERT INTO hourly VALUES(?,?,?,?,?,?)")?
                        .execute(params![app, account, models, minutes, hour, body])?;
                }
                facts::Kind::Signin => {
                    let data = facts::decompress(body)?;
                    let mut rows = Reader::new(&data);
                    while !rows.is_empty() {
                        let time = i64::try_from(rows.unsigned())?;
                        let account = std::str::from_utf8(take(&mut rows)?)?;
                        rows.byte();
                        tx.prepare_cached("INSERT OR IGNORE INTO signed VALUES(?,?,?)")?
                            .execute(params![app, clock.adjusted(time), account])?;
                    }
                    end(&rows)?;
                }
                facts::Kind::Account => {
                    let account = std::str::from_utf8(take(&mut key)?)?;
                    let fields = Fields::decode(body)?;
                    let get = |tag| {
                        fields
                            .0
                            .get(&tag)
                            .map(Vec::as_slice)
                            .context("Incomplete account")
                    };
                    let told = Reader::new(get(1)?).unsigned() as i64;
                    let saved: Option<Vec<u8>> = snapshot.db.query_row(
                        "SELECT max(body) FROM coverage WHERE book=? AND source=?",
                        params![book, format!("account:{app}:{account}")],
                        |row| row.get(0),
                    )?;
                    let (asked, issue) = saved
                        .map(|v| serde_json::from_slice::<(i64, Option<String>)>(&v))
                        .transpose()?
                        .unwrap_or((told, None));
                    let asked = clock.adjusted(asked);
                    let mut groups: Value = serde_json::from_slice(get(5)?)?;
                    let all = groups.as_array_mut().into_iter().flatten();
                    let limits = all.filter_map(|group| group["limits"].as_array_mut());
                    for limit in limits.flatten() {
                        // Its reset is a time of the provider.
                        if let Some(time) = limit["time"].as_i64() {
                            limit["time"] = json!(clock.adjusted(time));
                        }
                    }
                    let answer = json!({"key":account,"asked":asked,"issue":issue,"account":std::str::from_utf8(get(2)?)?,"plan":std::str::from_utf8(get(3)?)?,"credits":serde_json::from_slice::<Value>(get(4)?)?,"groups":groups});
                    tx.execute(
                        "INSERT INTO client VALUES(?,?,?,?)",
                        params![app, account, asked, answer.to_string()],
                    )?;
                }
                _ => unreachable!(),
            }
            Ok(())
        };
        match read() {
            // One of a newer version. It counts nowhere.
            Err(error) if book != 1 && !facts::damage::failed(&error) => {}
            read => read?,
        }
    }
    tx.commit()?;
    db.execute_batch("PRAGMA query_only=ON")?;
    Ok(db)
}
