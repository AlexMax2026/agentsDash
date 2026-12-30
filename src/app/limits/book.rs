//! What the clients said about their limits, as the history keeps it. The logs of a client can go away,
//! and most answers are never in a log, so nothing here is made again from another place.
use super::{Client, Limit};
use crate::{
    activity::adapters::App,
    history::{Folder, facts::clocks::Clock, read::observations},
    infra::paths::Paths,
};
use anyhow::Result;
use rusqlite::{Connection, params};

/// One reported percentage. The page can combine repeats after resolving their account.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Reading {
    pub app: String,
    /// The key of its account, as in `Client`. Empty when it comes from a log, which does not tell.
    pub account: String,
    /// The models that it covers, empty for all of them.
    pub models: String,
    pub plan: String,
    pub minutes: i64,
    pub resets: i64,
    pub used: f64,
    /// These times are equal until consecutive observations are combined.
    pub time: i64,
    pub until: i64,
}

pub(super) const TABLES: &str = "
CREATE TABLE signed(
    app TEXT NOT NULL, time INTEGER NOT NULL, account TEXT NOT NULL,
    PRIMARY KEY(app,time,account)) STRICT, WITHOUT ROWID;
CREATE TABLE client(
    app TEXT NOT NULL, account TEXT NOT NULL, asked INTEGER NOT NULL, answer TEXT NOT NULL,
    PRIMARY KEY(app,account)) STRICT, WITHOUT ROWID;";

#[derive(Clone, Copy)]
pub(super) struct Rows<'a>(pub &'a Connection);

pub(super) struct Book {
    pub db: Connection,
}

impl Book {
    /// The sign-ins and the last answers of the clients here. It asks no client.
    pub fn told(paths: &Paths) -> Result<Self> {
        let db = match Folder::new(&paths.state)?.snapshot()? {
            Some(history) => observations::for_book(&history, 1, TABLES, None, &Clock::default())?,
            None => {
                let db = crate::history::memory()?;
                db.execute_batch(TABLES)?;
                db
            }
        };
        Ok(Self { db })
    }

    pub fn rows(&self) -> Rows<'_> {
        Rows(&self.db)
    }

    pub fn client(&self, app: App) -> Result<Option<Client>> {
        Ok(self.rows().clients(app)?.into_iter().next())
    }
}

impl Rows<'_> {
    /// A client also reports zero for a window that nobody used, so a zero names no reset.
    /// Whether it gives a window back shows with the readings of all computers.
    pub fn readings(self) -> Result<Vec<Reading>> {
        let correction: Vec<u8> = self
            .0
            .query_row("SELECT data FROM correction", [], |r| r.get(0))?;
        let clock: crate::history::facts::clocks::Clock = serde_json::from_slice(&correction)?;
        let mut scan=self.0.prepare("SELECT app,account,models,minutes,body FROM hourly ORDER BY app,models,minutes,account,hour")?;
        let mut rows = scan.query([])?;
        let mut result = Vec::new();
        let mut last = None;
        let mut resets = 0;
        while let Some(r) = rows.next()? {
            let group: (String, String, i64, String) = (r.get(0)?, r.get(2)?, r.get(3)?, r.get(1)?);
            if last.as_ref() != Some(&group) {
                resets = 0;
            }
            for reading in crate::history::write::observations::readings(r.get_ref(4)?.as_blob()?)?
            {
                if let Some(t) = reading.reset_minute {
                    resets = t * 60000;
                }
                let item = Reading {
                    app: group.0.clone(),
                    models: group.1.clone(),
                    minutes: group.2,
                    account: group.3.clone(),
                    resets: if reading.tenths == 0 { 0 } else { resets },
                    plan: reading.plan,
                    used: reading.tenths as f64 / 10.,
                    time: clock.adjusted(reading.time),
                    until: clock.adjusted(reading.time),
                };
                if reading.until > reading.time {
                    result.push(Reading {
                        time: clock.adjusted(reading.until),
                        until: clock.adjusted(reading.until),
                        ..item.clone()
                    });
                }
                result.push(item);
            }
            last = Some(group);
        }
        result.sort_by(|a, b| {
            (&a.app, &a.models, a.minutes, a.time, &a.account, &a.plan)
                .cmp(&(&b.app, &b.models, b.minutes, b.time, &b.account, &b.plan))
                .then_with(|| a.used.total_cmp(&b.used))
                .then(a.resets.cmp(&b.resets))
        });
        result.dedup();
        Ok(result)
    }
    /// Whether a limit comes from one of the hourly observations of a book.
    pub(super) fn tells(self, app: App, models: &str, limit: &Limit) -> Result<bool> {
        let correction: Vec<u8> =
            (self.0).query_row("SELECT data FROM correction", [], |r| r.get(0))?;
        let clock: crate::history::facts::clocks::Clock = serde_json::from_slice(&correction)?;
        // An observation is in the hour in which it began. The clocks can differ by some minutes.
        let hour = limit.time.div_euclid(3_600_000);
        let mut query = self.0.prepare_cached(
            "SELECT body FROM hourly WHERE app=? AND models=? AND minutes=? AND hour BETWEEN ? AND ?",
        )?;
        let mut rows = query.query(params![
            app.label(),
            models,
            limit.minutes,
            hour - 2,
            hour + 2
        ])?;
        while let Some(row) = rows.next()? {
            let body = row.get_ref(0)?.as_blob()?;
            for seen in crate::history::write::observations::readings(body)? {
                let times = [seen.time, seen.until].map(|at| clock.adjusted(at));
                if times.contains(&limit.time) && seen.tenths as f64 / 10. == limit.used {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Who was signed in from when, oldest first.
    pub fn signed(self, app: App) -> Result<Vec<(i64, String)>> {
        Ok(self
            .0
            .prepare("SELECT time,account FROM signed WHERE app=? ORDER BY time,account")?
            .query_map([app.label()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The last answers for all accounts, newest first.
    pub fn clients(self, app: App) -> Result<Vec<Client>> {
        let answers: Vec<String> = self
            .0
            .prepare("SELECT answer FROM client WHERE app=? ORDER BY asked DESC")?
            .query_map([app.label()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        // An answer that an older version wrote is asked for again.
        let answers = answers.iter();
        Ok(answers
            .filter_map(|text| serde_json::from_str(text).ok())
            .collect())
    }
}

/// The minutes of a limit, which clients round differently too.
pub(super) fn length(limit: &Limit) -> i64 {
    (limit.minutes + 2) / 5 * 5
}
