//! What waits for one computer, and when it goes. The caller brings the
//! time, so nothing here reads a clock.
//!
//! ```text
//! writer: rows, choices ---+
//! live record: steps ------+-> Cadence --> due: nothing | a word | the records
//! that computer: page, hurry +
//! ```
use std::time::{Duration, Instant};

/// A question, a failure, or the start or end of a turn. Several in a row go as one.
const URGENT: Duration = Duration::from_millis(500);
/// Any other step, while a page is visible over there.
const STEP: Duration = Duration::from_secs(1);
/// New records of the session that is open over there.
const OPEN: Duration = Duration::from_secs(5);
const RECORDS: Duration = Duration::from_secs(60);
/// The longest wait for an answer, and between two statements.
pub(super) const ANSWER: Duration = Duration::from_secs(25);
/// Bytes of own records for one computer in a UTC day, until `OPEN` ends for that day.
const DAILY: u64 = 40_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Due {
    /// A message without records.
    Word,
    /// An exchange of records, with the statement that belongs to them.
    Records,
}

/// What this computer has that the last exchange did not bring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct News {
    pub choice: bool,
    pub open: bool,
    pub records: bool,
    pub statement: bool,
}

#[derive(Default)]
pub(super) struct Cadence {
    records: Option<Instant>,
    open: Option<Instant>,
    statement: bool,
    hurry: bool,
    /// An exchange that began with permission keeps it to its last page.
    flowing: bool,
    exchanged: Option<Instant>,
    /// Records failed on one of the two sides. Not even a choice goes before.
    rest: Option<Instant>,
    step: Option<Instant>,
    urgent: Option<Instant>,
    word: bool,
    page: bool,
    sent: (i64, u64),
}

impl Cadence {
    pub fn news(&mut self, news: News, now: Instant) {
        let wait = |since: &mut Option<Instant>, new: bool| {
            *since = new.then(|| since.unwrap_or(now));
        };
        wait(&mut self.records, news.records);
        wait(&mut self.open, news.open);
        self.statement = news.statement;
        self.hurry |= news.choice && self.rest.is_none_or(|until| until <= now);
    }
    pub fn hurry(&mut self) {
        (self.hurry, self.rest) = (true, None);
    }
    pub fn step(&mut self, urgent: bool, now: Instant) {
        let since = if urgent {
            &mut self.urgent
        } else {
            &mut self.step
        };
        since.get_or_insert(now);
    }
    /// Something about this computer itself has changed.
    pub fn word(&mut self) {
        self.word = true;
    }
    /// Whether a page is visible over there.
    pub fn watch(&mut self, page: bool) {
        self.hurry |= page && !self.page;
        self.page = page;
    }

    /// The next thing to send, and when. `day` is the present UTC day.
    pub fn next(&self, now: Instant, day: i64) -> Option<(Instant, Due)> {
        let open = if self.sent.0 == day && self.sent.1 >= DAILY {
            RECORDS
        } else {
            OPEN
        };
        let waiting = self.records.is_some() || self.open.is_some();
        // A statement never tells of records that are still waiting here.
        let statement =
            (self.statement && !waiting).then(|| self.exchanged.map_or(now, |last| last + ANSWER));
        let records = [
            self.hurry.then_some(now),
            self.open.map(|since| since + open),
            self.records.map(|since| since + RECORDS),
            statement,
        ]
        .into_iter()
        .flatten()
        .min();
        let word = [
            self.word.then_some(now),
            self.urgent.map(|since| since + URGENT),
            self.step.filter(|_| self.page).map(|since| since + STEP),
        ]
        .into_iter()
        .flatten()
        .min();
        match (records, word) {
            (Some(records), Some(word)) if word < records && records > now => {
                Some((word, Due::Word))
            }
            (Some(records), _) => Some((records, Due::Records)),
            (None, word) => word.map(|at| (at, Due::Word)),
        }
    }
    /// Own records can go with the exchange that is under way.
    pub fn flows(&mut self, now: Instant, day: i64) -> bool {
        self.flowing |= matches!(self.next(now, day), Some((at, Due::Records)) if at <= now);
        self.flowing
    }
    /// Both sides have everything. What came meanwhile is news again.
    pub fn exchanged(&mut self, now: Instant) {
        self.postpone(now);
        (self.records, self.rest) = (None, None);
    }
    /// One of the two computers cannot store or read its history at the moment.
    pub fn postpone(&mut self, now: Instant) {
        (self.records, self.open) = (Some(now), None);
        (self.statement, self.hurry, self.flowing) = (false, false, false);
        (self.exchanged, self.rest) = (Some(now), Some(now + RECORDS));
    }
    /// Every message carries the live record and what this computer says of itself.
    pub fn spoken(&mut self) {
        (self.step, self.urgent, self.word) = (None, None, false);
    }
    pub fn sent(&mut self, bytes: u64, day: i64) {
        if self.sent.0 != day {
            self.sent = (day, 0);
        }
        self.sent.1 += bytes;
    }
    pub fn traffic(&mut self) -> &mut (i64, u64) {
        &mut self.sent
    }
}

pub(super) const LONGEST: Duration = Duration::from_secs(300);
/// `spread` is a random number below 1.
pub(super) fn retry(failures: u32, watched: bool, spread: f64) -> Duration {
    let most = if watched { 60 } else { LONGEST.as_secs() };
    let base = (10u64 << failures.min(5)).min(most) as f64;
    Duration::from_secs_f64((base * (0.8 + 0.4 * spread)).min(most as f64))
}
