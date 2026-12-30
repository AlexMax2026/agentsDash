//! What the transcripts say about the threads. Most of the time goes to files here, so several OS
//! threads share the sessions.
use super::{
    Doing,
    rows::Rows,
    tail::{self, Tail},
    threads::{Names, Thread, classify},
};
use crate::{
    activity::{adapters::App, index::agy_failure},
    infra::paths::Paths,
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, PoisonError},
};

const READERS: usize = 4;

#[derive(Default)]
pub(super) struct About {
    pub name: String,
    pub branch: String,
    pub tail: Option<Tail>,
}

pub(super) struct Logs<'a> {
    pub paths: &'a Paths,
    /// For each thread, the moment from which on its prompts, calls and replies are shown.
    pub since: &'a [i64],
    /// Calls that took this long can be told apart on the page. None when it shows none of them.
    pub long: Option<i64>,
}

/// Runs work on all items, several at a time, and returns the results in the order of the items.
/// Each OS thread makes its own worker.
pub(super) fn share<T, R: Send, W: FnMut(T) -> R>(
    items: impl Iterator<Item = T> + Send,
    worker: impl Fn() -> W + Sync,
) -> Vec<R> {
    let next = Mutex::new(items.enumerate());
    let take = || {
        let mut work = worker();
        let mut done = Vec::new();
        loop {
            let item = next.lock().unwrap_or_else(PoisonError::into_inner).next();
            let Some((i, item)) = item else { return done };
            done.push((i, work(item)));
        }
    };
    let mut done = std::thread::scope(|scope| {
        let readers: Vec<_> = (1..READERS).map(|_| scope.spawn(take)).collect();
        let mut done = take();
        for reader in readers {
            match reader.join() {
                Ok(more) => done.extend(more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, result)| result).collect()
}

/// The indexed end of a transcript. A compressed one is finished and cannot be read from its end.
fn end(paths: &Paths, app: App, path: &str, offset: i64, titled: bool) -> Option<Tail> {
    let file = Path::new(path);
    if !paths.readable(app, file) || file.extension().is_some_and(|v| v == "zst") {
        return None;
    }
    let mut tail = tail::read(file, app, offset.try_into().ok()?, titled).ok()?;
    if let Some((step, since)) = tail.agy_last
        && let Some(relative) = paths.source(app, file)
        && let Some((time, code)) = agy_failure(file, relative, step, since)
    {
        let (doing, text) = match code {
            Some(429) => (Doing::Limit, String::new()),
            Some(code) => (Doing::Error, format!("Request failed (HTTP {code})")),
            None => (Doing::Error, String::new()),
        };
        tail.end = Some(tail::End { time, text, doing });
    }
    Some(tail)
}

impl Logs<'_> {
    pub(super) fn read(
        &self,
        threads: &mut [Thread],
        names: &mut Names,
        roots: &[usize],
    ) -> Vec<About> {
        let list = self.paths.home.join(".codex/session_index.jsonl");
        let titles = (threads.iter().any(|t| t.app == App::Codex) && self.paths.plain(&list))
            .then(|| tail::codex_names(&list).ok())
            .flatten()
            .unwrap_or_default();
        self.each(threads, names, |i, t, names, rows| {
            let root = roots[i] == i;
            if !t.here {
                // The log is on another computer, and so are the words.
                t.unread.clear();
                return About::default();
            }
            // Only sessions show what was asked.
            for (at, row) in std::mem::take(&mut t.unread) {
                let (time, words) = &mut t.track.prompts[at];
                if root && *time >= self.since[i] {
                    *words = rows.prompt(t.app, &row.path, row.pos).1;
                }
            }
            // Nothing of it is shown. While its turn is open, only its file says that it finished.
            if !root && t.track.turn().is_none() && t.track.last < self.since[i] {
                t.track.close(t.track.last);
                return About::default();
            }
            self.about(t, root, names, &titles)
        })
    }

    pub(super) fn classify(&self, threads: &mut [Thread], names: &mut Names) {
        self.each(threads, names, |_, _, _, _| ());
    }

    fn each<R: Send>(
        &self,
        threads: &mut [Thread],
        names: &mut Names,
        more: impl Fn(usize, &mut Thread, &Names, &mut Rows) -> R + Sync,
    ) -> Vec<R> {
        let known = &*names;
        let done = share(threads.iter_mut().enumerate(), || {
            let mut rows = Rows::new(self.paths);
            let more = &more;
            move |(i, t): (usize, &mut Thread)| {
                let programs = classify(t, known, self.since[i], self.long, &mut rows);
                (programs, more(i, t, known, &mut rows))
            }
        });
        // Numbered in the order of the threads, not in the order in which they were read.
        let mut results = Vec::with_capacity(done.len());
        for (t, (programs, more)) in threads.iter_mut().zip(done) {
            for (i, name) in programs {
                t.track.calls[i].program = Some(names.id(&name));
            }
            results.push(more);
        }
        results
    }

    fn about(
        &self,
        t: &mut Thread,
        root: bool,
        names: &Names,
        titles: &HashMap<String, String>,
    ) -> About {
        let file = Path::new(&*t.log.path);
        // A subagent hands its result back with a last call, without another reply.
        let handed = t.track.calls.last().is_some_and(|c| {
            let tool = &names[c.tool];
            (c.end, c.failed) == (Some(t.track.last), Some(false))
                && (matches!(tool, "SubagentHandback" | "StructuredOutput")
                    || (t.app == App::Agy && tool == "finish"))
        });
        let mut finished = !root && (handed || t.track.turn().is_none());
        let (mut name, mut branch) = match t.app {
            App::Codex if self.paths.readable(t.app, file) => {
                let (branch, task) = tail::head(file).unwrap_or_default();
                let name = titles.get(&t.id).filter(|_| root).cloned();
                (name.unwrap_or(task), branch)
            }
            App::Claude if !root && self.paths.plain(&file.with_extension("meta.json")) => {
                let (task, done) = tail::subagent(file).unwrap_or_default();
                finished |= done;
                (task, String::new())
            }
            _ => Default::default(),
        };
        let mut tail = (!finished)
            .then(|| end(self.paths, t.app, &t.log.path, t.log.offset, root))
            .flatten();
        match &mut tail {
            Some(tail) => {
                if let Some(end) = &tail.end {
                    t.track.close(end.time);
                    if t.app == App::Agy && end.doing != Doing::Done {
                        t.track.last = t.track.last.max(end.time);
                    }
                }
                if !tail.title.is_empty() {
                    name = std::mem::take(&mut tail.title);
                }
                if !tail.branch.is_empty() {
                    branch = std::mem::take(&mut tail.branch);
                }
            }
            None => t.track.close(t.track.last),
        }
        About { name, branch, tail }
    }
}
