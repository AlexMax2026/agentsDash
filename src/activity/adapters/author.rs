//! Who wrote the text in the user's place. Clients put notices, reports of background tasks and
//! context of their own there too.
use super::{App, V, claude::format, codex::personal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    Person,
    Agent,
    Local,
    /// The person stopped the turn.
    Stop,
}

/// The store keeps the answer with each prompt. Raise `CURSOR_SCHEMA` when a rule changes, so that the
/// logs are read again.
pub(crate) fn author(app: App, row: &V) -> Author {
    match app {
        App::Claude => claude(row),
        App::Codex if context(row) => Author::Local,
        App::Codex | App::Agy => Author::Person,
    }
}

pub(crate) fn content(app: App, row: &V) -> &V {
    match app {
        App::Claude => format::content(row),
        App::Codex => {
            let p = &row["payload"];
            let places = [&p["content"], &p["message"], &p["item"]["content"]];
            places
                .into_iter()
                .find(|v| !v.is_null())
                .unwrap_or(&V::Null)
        }
        App::Agy => &row["content"],
    }
}

pub(crate) fn texts(content: &V) -> impl Iterator<Item = &str> {
    let blocks = content.as_array().into_iter().flatten();
    (content.as_str().into_iter()).chain(blocks.filter_map(|b| b["text"].as_str()))
}

fn claude(row: &V) -> Author {
    let said = texts(content(App::Claude, row)).next().unwrap_or_default();
    let starts = |marks: &[&str]| marks.iter().any(|m| said.starts_with(m));
    if starts(&["[Request interrupted by user"]) {
        Author::Stop
    } else if starts(&["<local-command-", "<command-name>", "<bash-stdout>"]) {
        Author::Local
    } else if format::origin(row).map_or_else(
        || !starts(&["<task-notification>", "<system-reminder>"]),
        |origin| origin == "human",
    ) {
        Author::Person
    } else {
        Author::Agent
    }
}

/// Codex sends its own context in the user's place too. Only newer logs say so, in others the texts
/// tell by how they start. A prompt without text is an image.
fn context(row: &V) -> bool {
    if let Some(personal) = personal(&row["payload"]) {
        return !personal;
    }
    let marks = [
        "# AGENTS",
        "<environment_context>",
        "<recommended_plugins>",
        "<codex_internal_context",
    ];
    let mut all = texts(content(App::Codex, row)).peekable();
    all.peek().is_some() && all.all(|t| marks.iter().any(|mark| t.starts_with(mark)))
}
