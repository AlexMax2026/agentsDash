//! What the user chose on this computer, and the marks of every computer. Only the resident process
//! changes them, so a command asks it.
use super::{Host, Island};
use crate::{
    activity::reports::Now,
    app::prices,
    eval,
    history::{
        Folder,
        facts::{Choice, choices},
        personal,
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

pub(super) type Marks = BTreeMap<String, i64>;

/// Choices that outlive the process. Everything else starts fresh.
#[derive(Default)]
pub(super) struct Settings {
    pub paused: bool,
    pub island: Island,
}

pub(super) fn settings(paths: &Paths) -> Result<Settings> {
    let Some(here) = personal::here(paths)? else {
        return Ok(Settings::default());
    };
    Ok(Settings {
        paused: here.get("paused")?.unwrap_or_default(),
        island: here.get("island")?.unwrap_or_default(),
    })
}

/// The question that tells of a damaged file. Its only answer is that the user has read it.
const DAMAGE: &str = "settings";
/// The question that tells of files that the previous version has not moved. It comes back at every
/// start until they are.
const LEFT: &str = "previous";
fn said(id: &str, title: &str, detail: &str) -> Value {
    json!({"id":id,"title":title,"detail":detail,"actions":[{"id":"seen","label":"OK"}]})
}
fn is_own(question: &Value) -> bool {
    question["id"] == DAMAGE || question["id"] == LEFT
}
/// Whether this answers one of them. The connection answers all others.
pub(super) fn answers(op: &str, data: &Value) -> bool {
    op == "link-answer" && is_own(data)
}
/// Puts new questions in the place of the others. The connection does not know these.
pub(super) fn ask_only(questions: &mut Vec<Value>, others: impl IntoIterator<Item = Value>) {
    questions.retain(is_own);
    questions.extend(others);
}

/// The step of each session that the user marked as done, on any computer that is known.
pub(in crate::app) fn marks(paths: &Paths) -> Result<Marks> {
    let Some(history) = Folder::new(&paths.state)?.snapshot()? else {
        return Ok(Marks::new());
    };
    let marks = choices::values(&history.db, Choice::Done)?.into_iter();
    // An empty one was taken back.
    let marks = marks.filter_map(|mark| Some((mark.subject, mark.value.as_i64()?)));
    Ok(marks.collect())
}

/// The host of this process, for the commands that it answers itself, as on Windows.
static RUNNING: Mutex<Vec<Weak<Host>>> = Mutex::new(Vec::new());

fn running() -> MutexGuard<'static, Vec<Weak<Host>>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks the resident process for a change. None when there is none.
pub(in crate::app) fn change(paths: &Paths, op: &str, data: Value) -> Result<Option<Value>> {
    let host = (running().iter().filter_map(Weak::upgrade)).find(|h| h.paths.state == paths.state);
    if let Some(host) = host {
        return host.choose(op, data).map(Some);
    }
    #[cfg(target_os = "macos")]
    return super::socket::ask_running(paths, op, data);
    #[cfg(windows)]
    Ok(None)
}

/// What every computer does now, from the resident process. None when it does not run or is busy.
/// A page then shows how each session ended.
pub(in crate::app) fn sessions_now(paths: &Paths) -> Option<Now> {
    let host = (running().iter().filter_map(Weak::upgrade)).find(|h| h.paths.state == paths.state);
    if let Some(host) = host {
        return host.now().ok().flatten();
    }
    #[cfg(target_os = "macos")]
    return super::socket::ask_soon(paths, "now", Value::Null)
        .and_then(|now| serde_json::from_value(now).ok().flatten());
    #[cfg(windows)]
    None
}

/// Takes part in `change` until it is dropped.
pub(super) struct Present(Weak<Host>);
impl Present {
    pub(super) fn new(host: &Arc<Host>) -> Self {
        let host = Arc::downgrade(host);
        running().push(host.clone());
        Self(host)
    }
}
impl Drop for Present {
    fn drop(&mut self) {
        running().retain(|host| !Weak::ptr_eq(host, &self.0));
    }
}

impl Host {
    /// Repairs or replaces unreadable settings before anything uses them. The app starts in any case
    /// because the logs do not need them. `known` tells whether they could be read before.
    pub(super) fn mend(&self, known: bool) {
        let question = match personal::mend(&self.paths) {
            Ok(damage) => damage.map(|damage| said(DAMAGE, &damage.title(), &damage.detail())),
            Err(error) => {
                eprintln!("Could not read local settings: {error:#}");
                let title = "Local settings cannot be read";
                let detail = format!("{error:#}. They stay as they are.");
                Some(said(DAMAGE, title, &detail))
            }
        };
        // What cannot be read is told above.
        let left = personal::left_behind(&self.paths).unwrap_or(false);
        let left = left.then(|| {
            let detail = "The previous version did not move them, so this one shows no costs, no evaluations and not every mark, and local settings use their default values. Nothing was changed. Quit, let the previous version move them, and open this one again.";
            said(LEFT, personal::LEFT_BEHIND, detail)
        });
        let settings = (!known).then(|| settings(&self.paths).ok()).flatten();
        let mut core = self.core();
        if let Some(settings) = &settings {
            core.collect = !settings.paused;
        }
        core.update(|s| {
            s.questions.extend(question.into_iter().chain(left));
            if let Some(settings) = settings {
                s.island.island = settings.island;
            }
        });
    }

    /// The user has read one of these questions.
    pub(super) fn heard(&self, data: &Value) {
        // Without a file that can be used nothing was stored, and the next start tells it again.
        if data["id"] == DAMAGE
            && let Err(error) = personal::forget_damage(&self.paths)
        {
            eprintln!("Could not store that the damage is known: {error:#}");
        }
        (self.core()).update(|s| s.questions.retain(|question| question["id"] != data["id"]));
    }

    /// A change of the user. It is stored when this returns.
    pub(super) fn choose(&self, op: &str, data: Value) -> Result<Value> {
        match op {
            "done" | "undone" => {
                let id = data["id"].as_str().context("Expected a session.")?;
                let since = data["since"].as_i64();
                ensure!(since.is_some() == (op == "done"), "Expected a time.");
                self.mark(id, since)?;
            }
            "set-price" | "price-lists" => {
                prices::store(&self.paths, &self.history, op, data)?;
                self.told();
            }
            "optimize" => {
                let result = self.resources.command(&self.paths, &data.to_string());
                self.resources.wake();
                return result;
            }
            "evaluation" => {
                let op = data["op"].as_str().context("Expected an action.")?;
                return eval::edit(&self.paths, &self.history, op, &data["data"]);
            }
            _ => anyhow::bail!("Unknown request."),
        }
        Ok(json!({}))
    }

    fn mark(&self, id: &str, since: Option<i64>) -> Result<()> {
        let _choices = personal::hold();
        let subject = id.to_owned();
        self.history.wait(move |index| {
            let tx = index.writer.db.transaction()?;
            choices::decide(&tx, Choice::Done, subject.as_bytes(), json!(since))?;
            Ok(tx.commit()?)
        })?;
        self.told();
        Ok(())
    }

    /// Something changed that other computers and the open sessions have to follow now.
    fn told(&self) {
        self.history.changed.notify_one();
        self.sessions.look();
    }

    pub(super) fn save_paused(&self, paused: bool) -> Result<()> {
        self.set("paused", &paused)
    }

    pub(super) fn save_island(&self, island: &Island) -> Result<()> {
        self.set("island", island)
    }

    fn set(&self, key: &str, value: &impl Serialize) -> Result<()> {
        let _choices = personal::hold();
        personal::change(&self.paths)?.set(key, value)
    }

    /// Another computer can have marked a session as done or taken that back. The next look by
    /// itself could be 15 seconds away.
    pub(super) fn heed_marks(&self) {
        // The next look tells why they cannot be read.
        if let Ok(marks) = marks(&self.paths)
            && self.sessions.differ(&marks)
        {
            self.sessions.look();
        }
    }
}
