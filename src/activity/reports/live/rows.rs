//! Rows of transcripts, read again where the store says they are and never stored: who wrote a
//! prompt, what a call was asked to do, and how an answer divides.
use super::{
    tail::line,
    track::{Mark, Row},
};
use crate::{
    activity::adapters::{
        App, Author, agy_arguments, agy_plain_id, author, content, texts, timestamp,
    },
    infra::{paths::Paths, platform},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::{fs::File, path::Path};

/// Most rows fit in one read. The indexer skips the ones over the limit too.
const CHUNK: usize = 8 << 10;
const LIMIT: usize = 32 << 20;

pub(super) struct Rows<'a> {
    paths: &'a Paths,
    /// The last file stays open, since most rows follow another one of the same session.
    open: Option<(String, Option<File>)>,
    data: Vec<u8>,
}

/// The arguments of a call. Skipping the rest of its row halves the time.
#[derive(Deserialize, Default)]
#[serde(default)]
struct CallRow {
    message: Blocks,
    #[serde(rename = "toolInputStreamMs")]
    stream: Option<i64>,
    payload: Payload,
    step_index: u64,
    thinking: Option<String>,
    content: Value,
    tool_calls: Vec<Block>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Blocks {
    content: Vec<Block>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Block {
    id: String,
    #[serde(alias = "args")]
    input: Value,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Payload {
    arguments: Value,
    input: Value,
}
/// What a row of Codex is, without what it holds.
#[derive(Deserialize, Default)]
#[serde(default)]
struct KindRow {
    timestamp: Value,
    payload: Kind,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Kind {
    r#type: String,
    item: Item,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
    r#type: String,
}

impl<'a> Rows<'a> {
    pub(super) fn new(paths: &'a Paths) -> Self {
        Self {
            paths,
            open: None,
            data: Vec::new(),
        }
    }

    /// The transcript is still there and has its rows in plain text.
    pub(super) fn has(&mut self, app: App, path: &str) -> bool {
        self.open(app, path).is_some()
    }

    fn open(&mut self, app: App, path: &str) -> Option<&File> {
        if self.open.as_ref().is_none_or(|(open, _)| open != path) {
            let file = Path::new(path);
            // A compressed transcript cannot be read from the middle.
            let plain =
                self.paths.readable(app, file) && file.extension().is_none_or(|v| v != "zst");
            let file = plain.then(|| File::open(file).ok()).flatten();
            self.open = Some((path.into(), file));
        }
        self.open.as_ref()?.1.as_ref()
    }

    fn read<T: DeserializeOwned>(&mut self, app: App, path: &str, pos: i64) -> Option<T> {
        self.open(app, path)?;
        let file = self.open.as_ref()?.1.as_ref()?;
        let start = u64::try_from(pos).ok()?;
        let mut size = 0;
        while size < LIMIT {
            let next = size + size.max(CHUNK);
            if self.data.len() < next {
                self.data.resize(next, 0);
            }
            let part = &mut self.data[size..next];
            let n = platform::read_at(file, part, start + size as u64).ok()?;
            let end = part[..n].iter().position(|b| *b == b'\n');
            size += end.unwrap_or(n);
            if end.is_some() || n == 0 {
                return serde_json::from_slice(&self.data[..size]).ok();
            }
        }
        None
    }

    /// The row that ends right before `end`, and where it starts.
    fn before<T: DeserializeOwned>(&mut self, app: App, path: &str, end: u64) -> Option<(u64, T)> {
        self.open(app, path)?;
        let file = self.open.as_ref()?.1.as_ref()?;
        let mut size = CHUNK;
        while size <= LIMIT {
            let start = end.saturating_sub(size as u64);
            let part = usize::try_from(end - start).ok()?;
            if self.data.len() < part {
                self.data.resize(part, 0);
            }
            platform::read_exact_at(file, &mut self.data[..part], start).ok()?;
            let rows = self.data[..part].strip_suffix(b"\n")?;
            let at = rows.iter().rposition(|b| *b == b'\n').map(|at| at + 1);
            if let Some(at) = at.or((start == 0).then_some(0)) {
                return Some((start + at as u64, serde_json::from_slice(&rows[at..]).ok()?));
            }
            size *= 2;
        }
        None
    }

    /// The arguments of a call, and for how long the model wrote them, if the row tells.
    pub(super) fn call(&mut self, app: App, row: &Row, id: &str) -> Option<(Value, Option<i64>)> {
        Self::parsed_call(app, self.read(app, &row.path, row.pos)?, id)
    }
    fn parsed_call(app: App, mut row: CallRow, id: &str) -> Option<(Value, Option<i64>)> {
        let block = match app {
            App::Claude => (row.message.content.into_iter()).find(|b| b.id == id),
            App::Agy => {
                let step = row.step_index;
                let id = &agy_plain_id(id).unwrap_or_else(|| id.into());
                (row.tool_calls.into_iter().enumerate())
                    .find(|(i, b)| b.id == *id || *id == format!("step-{step}/tool-{i}"))
                    .map(|(_, b)| Block {
                        input: agy_arguments(&b.input),
                        ..b
                    })
            }
            App::Codex => {
                let p = &mut row.payload;
                let input = [&mut p.arguments, &mut p.input];
                let input = input.into_iter().find(|v| v.is_string()).map(Value::take);
                return input.map(|input| (input, None));
            }
        };
        block.map(|b| (b.input, row.stream))
    }

    /// When Codex had thought about a reply or a call. It writes that down right before them, unless
    /// a command ends in between.
    pub(super) fn thought(&mut self, row: &Row) -> Option<i64> {
        let mut end = u64::try_from(row.pos).ok()?;
        loop {
            let (start, row) = self.before::<KindRow>(App::Codex, &row.path, end)?;
            match (
                row.payload.r#type.as_str(),
                row.payload.item.r#type.as_str(),
            ) {
                ("reasoning", _) => return timestamp(&row.timestamp),
                ("item_completed", "CommandExecution" | "SubAgentActivity") => end = start,
                _ => return None,
            }
        }
    }

    /// How much text of an agy answer is thinking, and how much each part after it has.
    pub(super) fn lengths(&mut self, row: &Row) -> Option<(i64, Vec<i64>)> {
        Self::parsed_lengths(self.read(App::Agy, &row.path, row.pos)?)
    }
    fn parsed_lengths(row: CallRow) -> Option<(i64, Vec<i64>)> {
        let size = |v: &Value| v.as_str().map_or_else(|| v.to_string().len(), str::len) as i64;
        let said = Some(size(&row.content)).filter(|n| *n > 0 && row.content.is_string());
        let calls = row.tool_calls.iter().map(|call| size(&call.input));
        let thinking = row.thinking.map_or(0, |text| text.len()) as i64;
        Some((thinking, said.into_iter().chain(calls).collect()))
    }

    /// Who wrote a prompt, and its first line if a person did. A row that cannot be read any more
    /// counts as one of a person.
    pub(super) fn prompt(&mut self, app: App, path: &str, pos: i64) -> (Option<Mark>, String) {
        let Some(row) = self.read::<Value>(app, path, pos) else {
            return (Some(Mark::Prompt(true)), String::new());
        };
        let author = author(app, &row);
        let mut said = String::new();
        if author == Author::Person {
            said = texts(content(app, &row))
                .map(|t| line(typed(t)))
                .find(|t| !t.is_empty())
                .unwrap_or_default();
        }
        (Mark::prompt(author), said)
    }
}

/// What a person typed. Clients put their own blocks around it, and some wrap the text itself.
fn typed(text: &str) -> &str {
    let mut rest = text.trim_start();
    let mut wrapped = None;
    while let Some((name, inside, after)) = block(rest) {
        if name != "system-reminder" {
            wrapped.get_or_insert(inside);
        }
        rest = after.trim_start();
    }
    if rest.is_empty() {
        wrapped.unwrap_or(rest)
    } else {
        rest
    }
}

/// The block a text starts with: its name, what is inside and what follows. The closing tag can
/// repeat the attributes.
fn block(text: &str) -> Option<(&str, &str, &str)> {
    let (tag, body) = text.strip_prefix('<')?.split_once('>')?;
    let name = tag.split_whitespace().next()?;
    let (inside, end) = body.split_once(&format!("</{name}"))?;
    let (rest, after) = end.split_once('>')?;
    (rest.is_empty() || rest.starts_with(' ')).then_some((name, inside, after))
}

/// Extract numeric hints while the adapter already has the row. No call text is retained.
pub(crate) fn history_hints(
    app: App,
    row: &Value,
    events: &[crate::activity::adapters::Event],
    previous: i64,
    thought: Option<i64>,
) -> Vec<crate::history::facts::events::Extra> {
    use crate::{history::facts::events::Extra, history::store::Kind};
    let mut hints = vec![Extra::default(); events.len()];
    let lengths = if app == App::Agy && !events.is_empty() {
        serde_json::from_value(row.clone())
            .ok()
            .and_then(Rows::parsed_lengths)
    } else {
        None
    };
    let mut done = lengths.as_ref().map_or(0, |v| v.0);
    let total = done + lengths.as_ref().map_or(0, |v| v.1.iter().sum::<i64>());
    let mut index = 0;
    for (event, e) in events.iter().zip(&mut hints) {
        let Some(kind) = Kind::parse(&event.kind) else {
            continue;
        };
        if kind.is_tool() {
            let (input, ms) = serde_json::from_value(row.clone())
                .ok()
                .and_then(|r| Rows::parsed_call(app, r, &event.call))
                .unzip();
            let task = super::work::Task::of(&event.label, input.as_ref());
            e.work = Some(task.kept());
            e.began = ms.flatten();
        } else if kind != Kind::Reply {
            continue;
        }
        if app == App::Codex {
            e.began = thought.map(|t| event.time - t);
        }
        if let Some(n) = lengths.as_ref().and_then(|v| v.1.get(index)) {
            let span = event.time - event.started_at_ms.unwrap_or(previous);
            if previous > 0 && span > 0 && total > 0 {
                let remaining = |sent: i64| {
                    span - ((i128::from(span) * i128::from(sent)) / i128::from(total)) as i64
                };
                e.began = Some(remaining(done));
                done += n;
                let end = remaining(done);
                e.ended = (end != 0).then_some(end);
            }
        }
        index += 1;
    }
    hints
}
