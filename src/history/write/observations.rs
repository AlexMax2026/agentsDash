//! A quota or sign-in row is a set, independent of the discovery order.
use crate::{
    activity::adapters::App,
    history::{
        History,
        facts::{self, Change, Dating, Fields, Kind, end, field, take},
        store::{
            DAY,
            codec::{Reader, put, put_signed},
        },
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Reading {
    pub time: i64,
    pub tenths: i64,
    pub reset_minute: Option<i64>,
    pub plan: String,
    pub until: i64,
}

type Signins = BTreeMap<(i64, Vec<u8>), BTreeSet<(i64, String, u8)>>;
#[derive(Default)]
pub struct Observations {
    readings: BTreeMap<(i64, Vec<u8>), BTreeSet<Reading>>,
    signins: Signins,
    records: Vec<Change>,
    checks: BTreeMap<String, Vec<u8>>,
}
pub(crate) fn encode(values: &BTreeSet<Reading>) -> Vec<u8> {
    let mut cols = Fields::default();
    let mut data: [Vec<u8>; 5] = Default::default();
    for value in values {
        put(&mut data[0], value.time as u64);
        put_signed(&mut data[1], value.tenths);
        if value.tenths != 0 {
            put_signed(&mut data[2], value.reset_minute.unwrap_or_default());
        }
        field(&mut data[3], value.plan.as_bytes());
        put_signed(&mut data[4], value.until - value.time);
    }
    for (i, v) in data.into_iter().enumerate() {
        cols.set(i as u32 + 1, v);
    }
    cols.encode()
}
pub fn readings(body: &[u8]) -> Result<BTreeSet<Reading>> {
    let plain = facts::decompress(body)?;
    let mut fields = Fields::decode(&plain)?;
    let mut get = |tag| fields.0.remove(&tag).context("Missing quota column");
    let data = [get(1)?, get(2)?, get(3)?, get(4)?, get(5)?];
    let [mut t, mut used, mut reset, mut plan, mut until] = data.each_ref().map(|v| Reader::new(v));
    let mut values = BTreeSet::new();
    while !t.is_empty() {
        let time = i64::try_from(t.unsigned())?;
        let tenths = used.signed();
        let reset_minute = (tenths != 0).then(|| reset.signed());
        values.insert(Reading {
            time,
            tenths,
            reset_minute,
            plan: std::str::from_utf8(take(&mut plan)?)?.to_owned(),
            until: time
                .checked_add(until.signed())
                .context("Invalid reading end")?,
        });
    }
    for r in [&t, &used, &reset, &plan, &until] {
        end(r)?;
    }
    Ok(values)
}
pub struct Quota<'a> {
    pub app: App,
    pub account: &'a str,
    pub models: &'a str,
    pub minutes: i64,
}
fn account_key(app: App, account: &str) -> Vec<u8> {
    let mut key = vec![app.number() as u8];
    field(&mut key, account.as_bytes());
    key
}
impl Observations {
    pub fn observe(&mut self, q: Quota<'_>, mut value: Reading) {
        if value.tenths == 0 {
            value.reset_minute = None;
        }
        let mut key = account_key(q.app, q.account);
        field(&mut key, q.models.as_bytes());
        put(&mut key, q.minutes as u64);
        let hour = value.time.div_euclid(3600000);
        put(&mut key, hour as u64);
        self.readings.entry((hour, key)).or_default().insert(value);
    }
    pub fn sign(&mut self, app: App, time: i64, account: &str, born: Option<i64>, log: bool) {
        if log && born.is_some_and(|t| t > time.saturating_add(600000)) {
            return;
        }
        let day = time.div_euclid(DAY);
        let mut key = vec![app.number() as u8];
        put(&mut key, day as u64);
        self.signins.entry((day, key)).or_default().insert((
            time,
            account.into(),
            if !log {
                0
            } else if born.is_some() {
                1
            } else {
                2
            },
        ));
    }
    pub fn account(&mut self, app: App, id: &str, answer: &Value) -> Result<()> {
        // A failed question moves the local check time, but leaves the last
        // successful answer and its portable sequence number alone.
        self.checks.insert(
            format!("account:{}:{id}", app.label()),
            serde_json::to_vec(&(answer["asked"].as_i64().unwrap_or(0), &answer["issue"]))?,
        );
        let mut body = Fields::default();
        let groups = &answer["groups"];
        let told = groups
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|g| g["limits"].as_array().into_iter().flatten())
            .filter_map(|l| l["time"].as_i64())
            .max()
            .unwrap_or(0);
        body.number(1, told as u64);
        for (i, k) in ["account", "plan"].iter().enumerate() {
            body.set(2 + i as u32, answer[*k].as_str().unwrap_or_default());
        }
        body.set(4, serde_json::to_vec(&answer["credits"])?);
        body.set(5, serde_json::to_vec(groups)?);
        self.records.push(Change::new(
            Kind::Account,
            account_key(app, id),
            0,
            body.encode(),
        ));
        Ok(())
    }
    pub(crate) fn run(&mut self, log: &str, place: i64, time: i64, fields: Fields) -> Result<()> {
        let mut key = vec![App::Claude.number() as u8];
        field(&mut key, log.as_bytes());
        put(&mut key, place.try_into()?);
        self.records.push(Change::new(
            Kind::Run,
            key,
            Dating::Timestamp.month(time)?,
            fields.encode(),
        ));
        Ok(())
    }
    pub(crate) fn merge(&mut self, later: Self) {
        for (key, set) in later.readings {
            self.readings.entry(key).or_default().extend(set);
        }
        for (key, set) in later.signins {
            self.signins.entry(key).or_default().extend(set);
        }
        let new = |old: &Change| {
            let mut records = later.records.iter();
            records.all(|record| (record.kind, &record.key) != (old.kind, &old.key))
        };
        self.records.retain(new);
        self.records.extend(later.records);
        self.checks.extend(later.checks);
    }
    /// Can be called again when the transaction fails.
    pub(crate) fn save(&self, db: &Connection) -> Result<()> {
        for ((hour, key), mut set) in self.readings.clone() {
            if let Some(existing) = facts::own_body(db, Kind::Limits, &key)? {
                set.extend(readings(&existing)?);
            }
            let data = zstd::bulk::compress(&encode(&set), 3)?;
            facts::put_record(
                db,
                &Change::new(Kind::Limits, key, Dating::Hour.month(hour)?, data),
            )?;
        }
        for ((day, key), mut set) in self.signins.clone() {
            if let Some(existing) = facts::own_body(db, Kind::Signin, &key)? {
                let raw = facts::decompress(&existing)?;
                let mut r = Reader::new(&raw);
                while !r.is_empty() {
                    let time = r.unsigned().try_into()?;
                    let id = std::str::from_utf8(take(&mut r)?)?.to_owned();
                    let source = r.byte();
                    ensure!(source <= 2, "Invalid sign-in source");
                    set.insert((time, id, source));
                }
                end(&r)?;
            }
            let mut data = vec![];
            for (time, id, source) in set {
                put(&mut data, time.try_into()?);
                field(&mut data, id.as_bytes());
                data.push(source);
            }
            facts::put_record(
                db,
                &Change::new(
                    Kind::Signin,
                    key,
                    Dating::Day.month(day)?,
                    zstd::bulk::compress(&data, 3)?,
                ),
            )?;
        }
        for c in &self.records {
            facts::put_record(db, c)?;
        }
        for (source, data) in &self.checks {
            db.prepare_cached(
                "INSERT INTO coverage SELECT 1,?,head,1,? FROM book WHERE id=1
                 ON CONFLICT(book,source) DO UPDATE SET number=excluded.number,body=excluded.body
                 WHERE coverage.body IS NOT excluded.body",
            )?
            .execute(params![source, data])?;
        }
        Ok(())
    }
}
impl History {
    pub fn observe(&mut self, observations: Observations) -> Result<()> {
        let tx = self.db.transaction()?;
        observations.save(&tx)?;
        tx.commit()?;
        Ok(())
    }
}
