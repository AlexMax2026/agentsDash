//! Event numbers, days, event keys and the stored text of third-party IDs.
//!
//! ```text
//! bit 62 ........ 47 | 46 ........ 23 | 22 ........ 0
//!      UTC day       |    session     |  arrival number
//! ```
use super::{
    DAY, Kind,
    codec::{Columns, Reader, put},
};
use crate::activity::adapters::App;
use anyhow::{Context, Result, ensure};

const SEQ_BITS: u32 = 23;
const SESSION_BITS: u32 = 24;
const DAY_BITS: u32 = 16;
pub const KEY_BYTES: usize = 7;

/// Where an event is stored. The packed form sorts by day, session and arrival, and changes when
/// the event moves, so other databases must not keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventId {
    pub day: u32,
    pub session: u32,
    pub seq: u32,
}
impl EventId {
    pub const LAST: i64 = (1 << SEQ_BITS) - 1;

    pub fn pack(self) -> Result<i64> {
        ensure!(
            self.day >> DAY_BITS == 0,
            "Day {} is after 2149-06-06",
            self.day
        );
        ensure!(
            self.session >> SESSION_BITS == 0,
            "Session {} is above the limit of an event ID",
            self.session
        );
        ensure!(
            self.seq >> SEQ_BITS == 0,
            "A session has more events than an event ID can count"
        );
        Ok(i64::from(self.day) << (SESSION_BITS + SEQ_BITS)
            | i64::from(self.session) << SEQ_BITS
            | i64::from(self.seq))
    }

    /// Fails for a negative number, which would otherwise name some other event.
    pub fn unpack(id: i64) -> Result<Self> {
        ensure!(id >= 0, "Invalid event ID {id}");
        let part = |shift: u32, bits: u32| (id >> shift) as u32 & ((1 << bits) - 1);
        Ok(Self {
            day: part(SESSION_BITS + SEQ_BITS, DAY_BITS),
            session: part(SEQ_BITS, SESSION_BITS),
            seq: part(0, SEQ_BITS),
        })
    }
}

/// The UTC day of a time in milliseconds. Times before 1970 belong to day 0, and times after
/// 2149-06-06 do not fit an event ID.
pub fn day(time: i64) -> Result<u32> {
    let day = time.max(0) / DAY;
    ensure!(day >> DAY_BITS == 0, "Time {time} is after 2149-06-06");
    Ok(day as u32)
}

pub fn key(text: &str) -> u64 {
    first_bytes(blake3::hash(text.as_bytes()))
}

/// A stored key as text: `Event::key` of an event that was read back, and the name of its row in the
/// tables of the gateway.
pub fn key_text(key: u64) -> String {
    format!("{key:014x}")
}

fn first_bytes(hash: blake3::Hash) -> u64 {
    let mut bytes = [0; 8];
    bytes[8 - KEY_BYTES..].copy_from_slice(&hash.as_bytes()[..KEY_BYTES]);
    u64::from_be_bytes(bytes)
}

/// The stored key of an event, worked out from its IDs in the order of `Fact::refs`. None when no
/// formula is known or an ID that it needs is empty.
///
/// The formulas are part of the format. A segment leaves out every key that its formula gives, so
/// a formula that exists never changes, not even a wrong one: the events written with it would get
/// other keys. The same holds for the texts of `App::label` and `Kind::label`, which it hashes. A
/// key that does not follow its formula is stored, which costs `KEY_BYTES`. A kind without a
/// formula may get one later, because all its keys are stored.
///
/// The text is built by `Cursor::parse` and, for a Codex turn with a UUID, by `codex_identity`.
pub fn derived(app: App, thread: &str, kind: Kind, refs: &[&str; 7]) -> Option<u64> {
    let [turn, _, request, response, _, call, _] = *refs;
    let global = ("", "");
    let in_turn = ("turn=", turn);
    let in_thread = ("", thread);
    let (scope, id) = match (app, kind) {
        (App::Codex, Kind::ToolResult | Kind::Execution | Kind::Approval) => (in_turn, ("", call)),
        (App::Codex, kind) if kind.is_tool() => (in_turn, ("", call)),
        (App::Codex, Kind::Usage) => (global, ("response:", response)),
        (App::Codex, Kind::Prompt | Kind::Context | Kind::Turn) => (in_turn, ("", turn)),

        (App::Claude, Kind::ToolResult | Kind::Approval) => (global, ("", call)),
        (App::Claude, kind) if kind.is_tool() => (global, ("", call)),
        (App::Claude, Kind::Decision) => (global, ("outcome:", call)),
        (App::Claude, Kind::Request) => (in_thread, ("", request)),

        (App::Agy, kind) if kind.is_tool() => (in_thread, ("", call)),
        (App::Agy, Kind::Usage | Kind::Reply) => (in_thread, ("", request)),
        (App::Agy, Kind::Prompt) => (in_thread, ("", turn)),
        _ => return None,
    };
    if id.1.is_empty() || (scope == in_turn && turn.is_empty()) {
        return None;
    }
    let mut hash = blake3::Hasher::new();
    for part in [
        app.label(),
        "|",
        scope.0,
        scope.1,
        "|",
        kind.label(),
        "|",
        id.0,
        id.1,
    ] {
        hash.update(part.as_bytes());
    }
    Some(first_bytes(hash.finalize()))
}

/// How third-party IDs start. The positions are on disk, so append only.
const PREFIXES: [&str; 14] = [
    "",
    "toolu_01",
    "req_011C",
    "msg_01",
    "msg_011C",
    "call_",
    "resp_",
    "exec-",
    "srvtoolu_01",
    "msg_",
    "req_",
    "toolu_",
    "agent-",
    "fc_",
];

// How the rest of an ID is stored. `form + FORMS * prefix` is one byte in the first text column.
const PLAIN: usize = 0;
const HEX: usize = 1;
const UUID: usize = 2;
const FORMS: usize = 3;

/// Shorter ones are rarely random, and as text they compress better.
const SHORTEST_HEX: usize = 8;
const UUID_LEN: usize = 36;
const UUID_BYTES: usize = 16;

fn is_dash(position: usize) -> bool {
    matches!(position, 8 | 13 | 18 | 23)
}
fn is_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}
fn nibble(digit: u8) -> u8 {
    if digit <= b'9' {
        digit - b'0'
    } else {
        digit - b'a' + 10
    }
}

/// Stores IDs in four columns, because random digits take half the space in binary.
#[derive(Default)]
pub struct TextWriter {
    forms: Vec<u8>,
    lengths: Vec<u8>,
    chars: Vec<u8>,
    binary: Vec<u8>,
}
impl TextWriter {
    pub fn push(&mut self, id: &str) {
        let (prefix, start) = PREFIXES
            .iter()
            .enumerate()
            .filter(|(_, start)| id.starts_with(**start))
            .max_by_key(|(_, start)| start.len())
            .unwrap_or((0, &""));
        let rest = &id.as_bytes()[start.len()..];
        let form = form(rest);
        self.forms.push((form + FORMS * prefix) as u8);
        match form {
            PLAIN => {
                put(&mut self.lengths, rest.len() as u64);
                self.chars.extend_from_slice(rest);
            }
            HEX => {
                put(&mut self.lengths, rest.len() as u64 / 2);
                self.digits(rest);
            }
            _ => self.digits(rest),
        }
    }

    fn digits(&mut self, text: &[u8]) {
        let mut digits = text.iter().filter(|byte| **byte != b'-');
        while let (Some(high), Some(low)) = (digits.next(), digits.next()) {
            self.binary.push(nibble(*high) << 4 | nibble(*low));
        }
    }

    pub fn into_columns(self, tag: u8) -> [(u8, Vec<u8>); 4] {
        [
            (tag, self.forms),
            (tag + 1, self.lengths),
            (tag + 2, self.chars),
            (tag + 3, self.binary),
        ]
    }
}

fn form(text: &[u8]) -> usize {
    let uuid = text.len() == UUID_LEN
        && text.iter().enumerate().all(|(i, byte)| {
            if is_dash(i) {
                *byte == b'-'
            } else {
                is_hex(*byte)
            }
        });
    if uuid {
        UUID
    } else if text.len() >= SHORTEST_HEX
        && text.len().is_multiple_of(2)
        && text.iter().all(|byte| is_hex(*byte))
    {
        HEX
    } else {
        PLAIN
    }
}

/// A column of IDs. One that was not recorded is told apart from one that ended too early.
struct Part<'a> {
    reader: Reader<'a>,
    recorded: bool,
}
impl<'a> Part<'a> {
    fn new(columns: &Columns<'a>, tag: u8) -> Self {
        let reader = columns.get(tag);
        Self {
            recorded: !reader.is_empty(),
            reader,
        }
    }
}

pub struct TextReader<'a> {
    forms: Reader<'a>,
    lengths: Part<'a>,
    chars: Part<'a>,
    binary: Part<'a>,
    /// A column was needed that was not recorded, so the place of every later ID is unknown.
    lost: bool,
}
impl<'a> TextReader<'a> {
    pub fn new(columns: &Columns<'a>, tag: u8) -> Self {
        Self {
            forms: columns.get(tag),
            lengths: Part::new(columns, tag + 1),
            chars: Part::new(columns, tag + 2),
            binary: Part::new(columns, tag + 3),
            lost: false,
        }
    }

    /// Appends the next ID to `out`. False after the last one. An ID that depends on a column
    /// that was not recorded is empty.
    pub fn next(&mut self, out: &mut String) -> Result<bool> {
        if self.forms.is_empty() {
            return Ok(false);
        }
        let code = usize::from(self.forms.byte());
        let prefix = PREFIXES
            .get(code / FORMS)
            .context("Unknown form of an ID")?;
        let form = code % FORMS;
        self.lost |= form != UUID && !self.lengths.recorded;
        if self.lost {
            return Ok(true);
        }
        let length = match form {
            UUID => UUID_BYTES,
            _ => self.lengths.reader.count(usize::MAX),
        };
        self.lengths.reader.finish()?;
        let part = if form == PLAIN {
            &mut self.chars
        } else {
            &mut self.binary
        };
        if length > 0 && !part.recorded {
            self.lost = true;
            return Ok(true);
        }
        let bytes = part.reader.take(length);
        part.reader.finish()?;
        out.push_str(prefix);
        match form {
            PLAIN => out.push_str(std::str::from_utf8(bytes)?),
            HEX => push_digits(out, bytes),
            _ => {
                for (i, group) in [0..4, 4..6, 6..8, 8..10, 10..16].into_iter().enumerate() {
                    if i > 0 {
                        out.push('-');
                    }
                    push_digits(out, &bytes[group]);
                }
            }
        }
        Ok(true)
    }
}

fn push_digits(out: &mut String, bytes: &[u8]) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
}
