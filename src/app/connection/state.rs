//! What two computers tell of themselves: codes, times and
//! names. Other code turns them into sentences. No text of a session and no
//! text of an error has a place in these types.
use super::*;
use crate::activity::adapters::APPS;

/// The major version of `/1/...`.
pub(super) const VERSION: u32 = 1;
/// A smaller difference between two clocks is not worth a word.
const CLOCK: i64 = 30_000;
const DAY: i64 = 86_400_000;
/// A computer without any contact since its pairing tried to call here by then: twice the longest
/// wait between two attempts.
const BOTH_TRIED: i64 = 2 * super::cadence::LONGEST.as_millis() as i64;
pub(super) const TRIED: usize = 20;

/// How another computer reaches this one. Told on every connection and after
/// every change, so a new address or port never breaks the link.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Introduction {
    pub addresses: Vec<String>,
    pub port: u16,
    pub name: String,
    #[serde(default)]
    pub hostname: bool,
    pub system: String,
}

/// What is wrong at the computer that says it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "code", rename_all = "camelCase")]
pub(super) enum Problem {
    /// The user stopped collecting, or it failed. Everything else goes on.
    Stopped {
        since: i64,
    },
    DiskFull {
        since: i64,
    },
    /// The history cannot be written for another reason.
    HistoryPaused {
        since: i64,
    },
}
impl Problem {
    /// What the writer says. `stopped` is known for longer than the app runs.
    pub fn of(state: &Trouble, stopped: Option<i64>, now: i64) -> Vec<Self> {
        let storing = match (state.full(now), state.ended) {
            (Some(since), _) => Some(Self::DiskFull { since }),
            (_, since) => since.map(|since| Self::HistoryPaused { since }),
        };
        let stopped = stopped.map(|since| Self::Stopped { since });
        stopped.into_iter().chain(storing).collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Bye {
    Closed,
    Restarting,
    /// The last message to a computer that was just removed.
    Removed(link::Removal),
}
impl Bye {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Restarting => "restarting",
            Self::Removed(_) => "removed",
        }
    }
}

/// A failed attempt to reach the other computer, told at the next contact.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Missed {
    pub at: i64,
    pub address: String,
    pub reason: link::Reason,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Try {
    pub works: bool,
    pub at: i64,
    /// macOS keeps the app from the local network.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub denied: bool,
}
impl Try {
    pub fn new(works: bool) -> Self {
        Self {
            works,
            at: now(),
            denied: false,
        }
    }
}
/// Which of two computers can call the other one.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Reach {
    pub out: Option<Try>,
    #[serde(rename = "in")]
    pub into: Option<Try>,
    /// When it was last tried from here while the other one was connected.
    pub probed: Option<i64>,
}
impl Reach {
    /// The called computer tries the other way after a pairing, once a day, and
    /// again after a failure that could also mean that the other one was off.
    pub fn due(&self, paired: i64, now: i64) -> bool {
        self.probed.is_none_or(|at| {
            at < paired || now - at >= DAY || self.out.is_some_and(|o| !o.works && o.at > at)
        })
    }
    /// `alone`: how long there was no contact at all since the pairing. After one, silence rather
    /// means that the other computer is off, and nobody can tell from here.
    fn view(&self, alone: Option<i64>) -> Value {
        let works = |t: Option<Try>| t.map(|t| t.works);
        let state = match (works(self.out), works(self.into)) {
            (Some(true), Some(true)) => "both",
            (Some(true), _) => "out",
            (_, Some(true)) => "in",
            (Some(false), into)
                if alone.is_some_and(|time| into.is_some() || time >= BOTH_TRIED) =>
            {
                "none"
            }
            _ => "unknown",
        };
        json!({"state":state,"out":self.out,"in":self.into})
    }
}

/// What the user of the other computer looks at.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Watched {
    #[serde(default)]
    pub page: bool,
    /// `<app>/<thread>`, told only to the computer that the session runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}
impl Watched {
    /// The key of the records of that session.
    pub fn key(&self) -> Option<Vec<u8>> {
        let (label, thread) = self.session.as_deref()?.split_once('/')?;
        let app = APPS.into_iter().find(|app| app.label() == label)?;
        (1..=256).contains(&thread.len()).then(|| {
            let mut key = vec![app.number() as u8];
            crate::history::facts::field(&mut key, thread.as_bytes());
            key
        })
    }
}

/// Everything known about one computer that is not in its history.
#[derive(Default)]
pub(super) struct About {
    pub app: Option<String>,
    /// It speaks another major version of the exchange.
    pub unsupported: bool,
    pub problems: Vec<Problem>,
    /// When it said goodbye, and whether it is coming back at once.
    pub left: Option<(i64, bool)>,
    pub reach: Reach,
    pub difference: Option<i64>,
    /// Attempts from here since the last contact, and what it tried before it.
    pub missed: Vec<Missed>,
    pub theirs: Vec<Missed>,
}
impl About {
    pub fn clock(&self) -> Option<i64> {
        self.difference.filter(|d| d.unsigned_abs() > CLOCK as u64)
    }
    pub fn view(&self, connected: bool, heard: Option<i64>, paired: i64) -> Value {
        let alone = heard.is_none().then(|| now().saturating_sub(paired));
        // Every app of this major version answers the others of it. One that does not is newer, unless
        // it is known to be older.
        let update = self
            .unsupported
            .then(|| match self.app.as_deref().map(compare) {
                Some("older") => "there",
                _ => "here",
            });
        json!({
            "connected":connected,"heard":heard,
            "closed":self.left.map(|(since,restarting)|json!({"since":since,"restarting":restarting})),
            "problems":self.problems,
            "app":self.app,
            "version":if self.unsupported{Some("unsupported")}else{self.app.as_deref().map(compare)},
            "update":update,
            "direction":self.reach.view(alone),
            "clock":self.clock().map(|d|json!({"difference":d})),
            "tried":self.missed,"theirs":self.theirs,
        })
    }
}
/// How the app of the other computer relates to this one.
fn compare(app: &str) -> &'static str {
    let parse = |text: &str| -> Vec<u64> {
        text.split(['.', '-', '+'])
            .map_while(|n| n.parse().ok())
            .collect()
    };
    match parse(app).cmp(&parse(env!("CARGO_PKG_VERSION"))) {
        std::cmp::Ordering::Less => "older",
        std::cmp::Ordering::Equal => "same",
        std::cmp::Ordering::Greater => "newer",
    }
}
