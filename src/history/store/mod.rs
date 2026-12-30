//! The events in the history. They are packed by session and day into segments, and everything a report
//! adds up is kept beside them.
//!
//! ```text
//! write   Event -> dims -> Fact -> link -> segment + rollup + identity
//! read    rollup -> Sums         segment -> Scan (core columns) or Fact (everything)
//! ```
//!
//! `codec`, `segment`, `link`, `rollup` and `merge` are pure, and `view` holds one session in memory.
//! Only `dims`, `files`, `identity`, `read` and `write` run SQL. Queries go through `read::Snapshot`.
//!
//! Numbers, tags and positions on disk are never reused. A new kind, class, prefix, key formula or price
//! limit and any change to blocks need another format of their records, see `facts`. A new column, field
//! of the sums, purpose or author raises the rule in `derive::books`.
pub mod codec;
pub mod dims;
pub mod dump;
pub mod files;
pub mod identity;
pub mod ids;
pub mod link;
pub mod merge;
pub mod read;
pub mod rollup;
pub mod segment;
pub mod view;
pub mod write;

use crate::{
    activity::adapters::{App, Author, Purpose, TurnStart, Usage},
    infra::paths::Paths,
};
use anyhow::{Context, Result};
use std::{cmp::Ordering, collections::HashMap, fs, path::PathBuf, sync::Arc};

/// Milliseconds in a UTC day.
pub const DAY: i64 = 86_400_000;
/// Milliseconds in one rollup slot.
pub const SLOT: i64 = 900_000;
/// Events per segment.
pub const SEGMENT: usize = 512;

// Names with fixed numbers, written when the history is created. Rules compare these numbers.
pub const EMPTY: u32 = 0;
pub const IMAGE_BLOCK: u32 = 1;
pub const EXEC: u32 = 2;
pub const ERROR: u32 = 3;
pub const ABORTED: u32 = 4;
pub(crate) const NAMES: [(u32, &str); 5] = [
    (EMPTY, ""),
    (IMAGE_BLOCK, "Image block"),
    (EXEC, "exec"),
    (ERROR, "Error"),
    (ABORTED, "Aborted"),
];

// Positions in `Fact::refs`.
pub const TURN: usize = 0;
pub const ROOT_TURN: usize = 1;
pub const REQUEST: usize = 2;
pub const RESPONSE: usize = 3;
pub const LINKED: usize = 4;
pub const CALL: usize = 5;
pub const SOURCE_SESSION: usize = 6;

/// Numbers in `session.app`, `profile.app` and `file.app`. Never reuse one.
impl App {
    pub fn number(self) -> u32 {
        match self {
            Self::Codex => 1,
            Self::Claude => 2,
            Self::Agy => 3,
        }
    }
    pub fn from_number(number: u32) -> Option<Self> {
        match number {
            1 => Some(Self::Codex),
            2 => Some(Self::Claude),
            3 => Some(Self::Agy),
            _ => None,
        }
    }
}

/// The kind of an event. The numbers are on disk, so append only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Kind {
    ToolResult,
    Usage,
    Command,
    Request,
    ToolCall,
    FileTool,
    Reply,
    Execution,
    Prompt,
    Subagent,
    File,
    Image,
    Context,
    Turn,
    Decision,
    Attachment,
    Error,
    Gap,
    Approval,
    ImageTool,
    Output,
    ResponseAttachment,
}
impl Kind {
    /// In the order of the numbers.
    pub const ALL: [Self; 22] = [
        Self::ToolResult,
        Self::Usage,
        Self::Command,
        Self::Request,
        Self::ToolCall,
        Self::FileTool,
        Self::Reply,
        Self::Execution,
        Self::Prompt,
        Self::Subagent,
        Self::File,
        Self::Image,
        Self::Context,
        Self::Turn,
        Self::Decision,
        Self::Attachment,
        Self::Error,
        Self::Gap,
        Self::Approval,
        Self::ImageTool,
        Self::Output,
        Self::ResponseAttachment,
    ];

    pub fn number(self) -> u8 {
        self as u8
    }
    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.get(usize::from(number)).copied()
    }

    /// The text in `adapters::Event::kind`. `ids::derived` hashes it, so it never changes.
    pub fn label(self) -> &'static str {
        match self {
            Self::ToolResult => "Tool result",
            Self::Usage => "Usage",
            Self::Command => "Command",
            Self::Request => "Request",
            Self::ToolCall => "Tool call",
            Self::FileTool => "File tool",
            Self::Reply => "Reply",
            Self::Execution => "Execution",
            Self::Prompt => "Prompt",
            Self::Subagent => "Subagent",
            Self::File => "File",
            Self::Image => "Image",
            Self::Context => "Context",
            Self::Turn => "Turn",
            Self::Decision => "Decision",
            Self::Attachment => "Attachment",
            Self::Error => "Error",
            Self::Gap => "Gap",
            Self::Approval => "Approval",
            Self::ImageTool => "Image tool",
            Self::Output => "Output",
            Self::ResponseAttachment => "Response attachment",
        }
    }
    pub fn parse(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.label() == label)
    }

    /// One call of a tool.
    pub fn is_tool(self) -> bool {
        matches!(
            self,
            Self::Command | Self::FileTool | Self::ImageTool | Self::ToolCall
        )
    }
    /// The bytes came from the model instead of going to it.
    pub fn received(self) -> bool {
        !matches!(self, Self::Prompt | Self::Attachment | Self::ToolResult)
    }
    /// For a message between client and model: 0 sent, 1 received.
    pub fn message(self) -> Option<usize> {
        let message = matches!(
            self,
            Self::Prompt
                | Self::Attachment
                | Self::ToolResult
                | Self::Reply
                | Self::ResponseAttachment
        );
        (message || self.is_tool()).then(|| usize::from(self.received()))
    }
}

/// Attributes that long runs of events share. Everything except `app` is a name number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Profile {
    pub project: u32,
    pub model: u32,
    /// `App::number`
    pub app: u32,
    pub effort: u32,
    pub requested: u32,
    pub returned: u32,
    pub observed: u32,
    pub version: u32,
    pub provider: u32,
    pub fingerprint: u32,
    pub window: u32,
}

/// Profiles by number. Numbers start at 1.
pub trait Profiles {
    fn fields(&mut self, id: u32) -> Result<Profile>;
    /// The number of this profile, new or known.
    fn add(&mut self, profile: Profile) -> Result<u32>;
}

#[derive(Clone, Debug, Default)]
pub struct MemoryProfiles {
    list: Vec<Profile>,
    numbers: HashMap<Profile, u32>,
}
impl Profiles for MemoryProfiles {
    fn fields(&mut self, id: u32) -> Result<Profile> {
        (id as usize)
            .checked_sub(1)
            .and_then(|i| self.list.get(i))
            .copied()
            .with_context(|| format!("Unknown profile {id}"))
    }
    fn add(&mut self, profile: Profile) -> Result<u32> {
        if let Some(&id) = self.numbers.get(&profile) {
            return Ok(id);
        }
        self.list.push(profile);
        let id = u32::try_from(self.list.len())?;
        self.numbers.insert(profile, id);
        Ok(id)
    }
}

/// The profiles that an event counts toward: sorted, unique and never empty. `Many` holds at
/// least two, so equal lists are equal values. Build it with `new` to keep it that way.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Linked {
    One(u32),
    Many(Box<[u32]>),
}
impl Linked {
    pub fn new(mut profiles: Vec<u32>) -> Option<Self> {
        profiles.sort_unstable();
        profiles.dedup();
        match profiles[..] {
            [] => None,
            [one] => Some(Self::One(one)),
            _ => Some(Self::Many(profiles.into())),
        }
    }
    pub fn as_slice(&self) -> &[u32] {
        match self {
            Self::One(one) => std::slice::from_ref(one),
            Self::Many(many) => many,
        }
    }
}
/// The order of the lists, so rollup rows sort the same way whatever their length.
impl Ord for Linked {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_slice().cmp(other.as_slice())
    }
}
impl PartialOrd for Linked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The response that an event belongs to, in the same session. An event without one names itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Anchor {
    pub day: u32,
    pub seq: u32,
}

/// The third-party IDs of one session. Number 0 is the empty ID.
#[derive(Clone, Debug)]
pub struct Ids {
    list: Vec<Arc<str>>,
    numbers: HashMap<Arc<str>, u32>,
}
impl Ids {
    pub fn new() -> Self {
        let mut ids = Self {
            list: Vec::new(),
            numbers: HashMap::new(),
        };
        ids.intern("");
        ids
    }
    pub fn intern(&mut self, id: &str) -> u32 {
        if let Some(&number) = self.numbers.get(id) {
            return number;
        }
        let number = self.list.len() as u32;
        let id: Arc<str> = id.into();
        self.list.push(id.clone());
        self.numbers.insert(id, number);
        number
    }
    /// The text of a number that `intern` returned. Any other number is a bug and panics.
    pub fn get(&self, number: u32) -> &str {
        &self.list[number as usize]
    }
    /// One more than the highest number, so it counts the empty ID.
    pub fn len(&self) -> usize {
        self.list.len()
    }
    /// Only the empty ID is known.
    pub fn is_empty(&self) -> bool {
        self.list.len() == 1
    }
}
impl Default for Ids {
    fn default() -> Self {
        Self::new()
    }
}

/// One event of a session. Names, profiles and IDs are numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    /// Arrival number within the session.
    pub seq: u32,
    pub time: i64,
    /// `ids::key` of the event key.
    pub key: u64,
    pub kind: Kind,
    /// Content class 0..=7, set by `link`.
    pub class: u8,
    pub purpose: Option<Purpose>,
    /// Who wrote the text in the user's place, on `Kind::Prompt` only. None when nobody asked.
    pub author: Option<Author>,
    /// The profile that the client recorded for the event itself.
    pub own: u32,
    /// Set by `link`. `One(own)` until then.
    pub linked: Linked,
    /// Set by `link`. The event itself until then.
    pub anchor: Anchor,
    /// Output tokens and milliseconds of a finished turn, set by `link` on `Kind::Turn` only.
    pub speed: Option<(i64, i64)>,
    pub label: u32,
    pub evidence: u32,
    pub source_type: u32,
    /// Numbers in the session's `Ids`, at `TURN` to `SOURCE_SESSION`.
    pub refs: [u32; 7],
    /// Number of the source file and where the line starts in it.
    pub file: i64,
    pub pos: i64,
    pub line: Option<u32>,
    pub bytes: Option<i64>,
    pub duration: Option<i64>,
    pub first_token: Option<i64>,
    pub exit: Option<i64>,
    pub started: Option<i64>,
    pub turn_start: Option<Box<TurnStart>>,
    pub reported_total: Option<bool>,
    pub blocks: Box<[u32]>,
    /// Present exactly when `kind` is `Kind::Usage`.
    pub usage: Option<Box<Usage>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: u32,
    pub app: App,
    pub thread: String,
    /// Name number of the parent's thread ID, `EMPTY` for none.
    pub parent: u32,
    /// Earliest and latest event time. Without meaning while `next` is 0.
    pub first: i64,
    pub last: i64,
    /// Next arrival number.
    pub next: u32,
    /// `link::outcome` of the last event.
    pub outcome: u8,
}

impl Paths {
    pub fn store(&self) -> PathBuf {
        crate::history::Folder::history_path(&self.state)
    }
    /// Size of the store on disk with its write-ahead log.
    pub fn store_bytes(&self) -> u64 {
        let file = self.store();
        let mut log = file.clone().into_os_string();
        log.push("-wal");
        [file, log.into()]
            .iter()
            .filter_map(|file| fs::metadata(file).ok())
            .map(|file| file.len())
            .sum()
    }
}

/// Single values by key. Reading a value as the other type is an error.
pub mod meta {
    use anyhow::Result;
    use rusqlite::{Connection, OptionalExtension, ToSql, params, types::FromSql};

    pub fn int(db: &Connection, key: &str) -> Result<Option<i64>> {
        get(db, key)
    }
    pub fn text(db: &Connection, key: &str) -> Result<Option<String>> {
        get(db, key)
    }
    pub fn set_int(db: &Connection, key: &str, value: i64) -> Result<()> {
        set(db, key, value)
    }
    pub fn set_text(db: &Connection, key: &str, value: &str) -> Result<()> {
        set(db, key, value)
    }

    fn get<T: FromSql>(db: &Connection, key: &str) -> Result<Option<T>> {
        Ok(db
            .prepare_cached("SELECT value FROM meta WHERE key=?")?
            .query_row([key], |r| r.get(0))
            .optional()?)
    }
    fn set(db: &Connection, key: &str, value: impl ToSql) -> Result<()> {
        db.prepare_cached(
            "INSERT INTO meta VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        )?
        .execute(params![key, value])?;
        Ok(())
    }
}
