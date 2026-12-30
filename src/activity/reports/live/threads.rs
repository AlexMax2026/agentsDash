//! Every session since a moment, rebuilt from the events of the store.
use super::{
    super::{
        parts::Prices,
        pricing::{ModelPrice, model_price},
    },
    rows::Rows,
    tail::words,
    track::{Hint, Mark, Reply, Row, Track, What},
    work::{Task, Work},
};
use crate::{
    activity::adapters::{App, Author, CLAUDE_QUEUED},
    history::store::{
        EMPTY, Kind, Session,
        read::{Selection, Snapshot, Step},
    },
};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    ops::Index,
    sync::Arc,
};

/// Models, tools and programs repeat in thousands of spans, so each span carries the number of its
/// name.
#[derive(Default)]
pub(super) struct Names {
    ids: HashMap<String, usize>,
    /// The same by number in the store, which programs do not have.
    stored: HashMap<u32, usize>,
    pub list: Vec<String>,
}
impl Names {
    pub(super) fn id(&mut self, name: &str) -> usize {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.list.len();
        self.list.push(name.into());
        self.ids.insert(name.into(), id);
        id
    }
    fn stored(&mut self, snapshot: &Snapshot, name: u32) -> Result<usize> {
        if let Some(&id) = self.stored.get(&name) {
            return Ok(id);
        }
        let id = self.id(&snapshot.name(name)?);
        self.stored.insert(name, id);
        Ok(id)
    }
}
impl Index<usize> for Names {
    type Output = str;
    fn index(&self, id: usize) -> &str {
        &self.list[id]
    }
}

pub(super) struct Spend {
    pub time: i64,
    pub model: usize,
    pub input: i64,
    pub tokens: i64,
    pub usd: Option<f64>,
}

/// Where a transcript is now, and how far the collector has read it. Empty when the store does not
/// know it.
#[derive(Clone, Default)]
pub(super) struct Log {
    pub path: Arc<str>,
    pub offset: i64,
}

pub(super) struct Thread {
    pub app: App,
    /// Its latest event is of this computer, so its transcript is here as well.
    pub here: bool,
    /// The store kept how its answers divide and what its calls do.
    pub hinted: bool,
    pub session: u32,
    pub id: String,
    pub parent: Option<u32>,
    pub project: Arc<str>,
    pub model: usize,
    /// The latest transcript. Codex starts a new one when it resumes a session.
    pub log: Log,
    pub track: Track,
    /// The rows of the prompts whose words are not known yet, after the place among the prompts of
    /// `track`.
    pub unread: Vec<(usize, Row)>,
    pub spend: Vec<Spend>,
    /// The last step of agy, until it is known when it ended.
    last: Option<Last>,
}

struct Last {
    row: Row,
    start: i64,
    marks: Vec<(Mark, String, usize, Hint)>,
}

impl Thread {
    fn new(session: &Session, parent: Option<u32>, model: usize) -> Self {
        Self {
            app: session.app,
            here: true,
            hinted: true,
            session: session.id,
            id: session.thread.clone(),
            parent,
            project: "".into(),
            model,
            log: Log::default(),
            track: Track::new(session.app),
            unread: Vec::new(),
            spend: Vec::new(),
            last: None,
        }
    }

    fn add(&mut self, time: i64, row: Row, mark: Mark, call: &str) {
        if self.app != App::Agy {
            return self.track.add(time, &row, mark, call, self.model);
        }
        // The other apps write a step down when it ends, but agy notes when it starts. It ends when
        // the next one starts, unless that one had to wait for a prompt.
        let prompt = matches!(mark, Mark::Prompt(_));
        if self.last.as_ref().is_none_or(|last| last.row != row) {
            self.settle((!prompt).then_some(time));
        }
        if prompt {
            return self.track.add(time, &row, mark, call, self.model);
        }
        let hint = row.hint;
        let last = self.last.get_or_insert_with(|| Last {
            row,
            start: time,
            marks: Vec::new(),
        });
        last.marks.push((mark, call.into(), self.model, hint));
    }

    fn settle(&mut self, next: Option<i64>) {
        if let Some(step) = self.last.take() {
            let has = |test: fn(&Mark) -> bool| step.marks.iter().any(|(mark, ..)| test(mark));
            // An answer without calls ends the turn, and nothing tells how long it took.
            let last = has(|m| *m == Mark::Reply) && !has(|m| matches!(m, Mark::Call(_)));
            let end = next.filter(|_| !last).unwrap_or(step.start);
            let mut row = step.row;
            for (mark, call, model, hint) in step.marks {
                row.hint = hint;
                if mark == Mark::Answer {
                    let sent = Mark::Request;
                    self.track.add(step.start, &row, sent, "", model);
                }
                self.track.add(end, &row, mark, &call, model);
            }
        }
    }
}

#[derive(Clone)]
struct Own<'a> {
    project: Option<Arc<str>>,
    model: Option<usize>,
    price: Option<&'a ModelPrice>,
}

/// `rows` only resolves prompt authors when the store omits them.
pub(super) struct Loader<'a, 'b> {
    snapshot: &'a Snapshot,
    prices: Option<&'a Prices>,
    rows: &'a mut Rows<'b>,
    pub names: Names,
    /// Sessions of other computers count from this moment on, if that is later.
    pub elsewhere: i64,
    logs: HashMap<i64, Log>,
    profiles: HashMap<u32, Own<'a>>,
}

impl<'a, 'b> Loader<'a, 'b> {
    pub(super) fn new(
        snapshot: &'a Snapshot,
        prices: Option<&'a Prices>,
        rows: &'a mut Rows<'b>,
    ) -> Self {
        Self {
            snapshot,
            prices,
            rows,
            names: Names::default(),
            elsewhere: i64::MIN,
            logs: HashMap::new(),
            profiles: HashMap::new(),
        }
    }

    pub(super) fn load(&mut self, from: i64) -> Result<Vec<Thread>> {
        let all = [from, i64::MAX];
        let mut threads = Vec::new();
        for (_, session) in (self.snapshot).newest_days(all, &Selection::default())? {
            let home = self.snapshot.home(session)?;
            let range = match home {
                Some((_, false)) => [from.max(self.elsewhere), i64::MAX],
                _ => all,
            };
            let found = self.snapshot.steps(session, range)?;
            let Some(first) = found.steps.first() else {
                continue;
            };
            let mut thread = self.thread(&found.session)?;
            let hints = self.snapshot.hints(session, range)?;
            let mut order = Order::default();
            if thread.app == App::Agy {
                let before = [i64::MIN, first.time];
                let last = (self.snapshot).last(session, before, &Selection::default())?;
                order.time = last.map(|last| last.fact.time);
            }
            let (mut own, mut file, mut price) = (None, None, None);
            for step in &found.steps {
                if own.replace(step.own) != Some(step.own) {
                    price = self.describe(&mut thread, step.own)?;
                }
                // An event of another computer does not say where it was logged.
                if step.file != 0 && file.replace(step.file) != Some(step.file) {
                    thread.log = self.log(step.file)?;
                }
                order.next(step);
                let kept = hints.get(&(step.time, step.seq));
                let row = Row {
                    path: match step.file {
                        0 => "".into(),
                        _ => thread.log.path.clone(),
                    },
                    pos: match step.file {
                        0 => order.row,
                        _ => step.pos,
                    },
                    hint: Hint {
                        kept: kept.copied().unwrap_or_default(),
                        span: order.span,
                    },
                };
                self.add(&mut thread, step, row, found.calls.get(step.call), price)?;
            }
            thread.settle(None);
            // Events from before the history kept them have none.
            let mut kept = thread
                .track
                .calls
                .iter()
                .map(|call| call.row.hint.kept.work);
            if thread.here && kept.any(|work| work.is_none()) {
                thread.hinted = false;
            }
            if thread.track.last == 0 {
                // A command of the client itself, like `/model`, never reaches the model. A session with
                // nothing else did nothing.
                let Some(spent) = thread.spend.last() else {
                    continue;
                };
                // Codex can report usage just after the start of the window for a step from before it.
                thread.track.last = spent.time;
            }
            threads.push((first.time, thread));
        }
        threads.sort_by_key(|(first, thread)| (*first, thread.session));
        Ok(threads.into_iter().map(|(_, thread)| thread).collect())
    }

    /// Add the parent of a running subagent when it has been silent for the whole window itself.
    pub(super) fn adopt(&mut self, threads: &mut Vec<Thread>) -> Result<()> {
        const ALWAYS: [i64; 2] = [i64::MIN, i64::MAX];
        let mut known: HashSet<_> = threads.iter().map(|t| t.session).collect();
        let mut i = 0;
        while i < threads.len() {
            let parent = threads[i].parent.filter(|id| !known.contains(id));
            i += 1;
            let Some(parent) = parent else { continue };
            match (self.snapshot).last(parent, ALWAYS, &Selection::default())? {
                Some(last) => {
                    let mut thread = self.thread(&last.session)?;
                    self.describe(&mut thread, last.fact.own)?;
                    thread.log = self.log(last.fact.file)?;
                    thread.track.last = last.fact.time;
                    known.insert(parent);
                    threads.push(thread);
                }
                // Without events of its parent, the subagent stands for itself.
                None => threads[i - 1].parent = None,
            }
        }
        Ok(())
    }

    fn thread(&mut self, session: &Session) -> Result<Thread> {
        let parent = match session.parent {
            EMPTY => None,
            name => (self.snapshot).find(session.app, &self.snapshot.name(name)?)?,
        };
        let model = self.names.stored(self.snapshot, EMPTY)?;
        let mut thread = Thread::new(session, parent, model);
        let home = self.snapshot.home(session.id)?;
        thread.here = home.is_none_or(|(_, here)| here);
        Ok(thread)
    }

    fn log(&mut self, file: i64) -> Result<Log> {
        if let Some(log) = self.logs.get(&file) {
            return Ok(log.clone());
        }
        let log = self.snapshot.file(file)?.map(|file| Log {
            path: file.path.to_string_lossy().into(),
            offset: file.offset,
        });
        let log = log.unwrap_or_default();
        self.logs.insert(file, log.clone());
        Ok(log)
    }

    fn describe(&mut self, t: &mut Thread, own: u32) -> Result<Option<&'a ModelPrice>> {
        let own = match self.profiles.get(&own) {
            Some(known) => known.clone(),
            None => {
                let found = self.own(own)?;
                self.profiles.insert(own, found.clone());
                found
            }
        };
        if let Some(project) = own.project {
            t.project = project;
        }
        t.model = own.model.unwrap_or(t.model);
        Ok(own.price)
    }
    fn own(&mut self, own: u32) -> Result<Own<'a>> {
        let profile = self.snapshot.profile(own)?;
        let named = |name: u32| (name != EMPTY).then_some(name);
        let model = self.snapshot.name(profile.model)?;
        Ok(Own {
            project: (named(profile.project).map(|name| self.snapshot.name(name))).transpose()?,
            model: (named(profile.model).map(|name| self.names.stored(self.snapshot, name)))
                .transpose()?,
            price: self.prices.and_then(|prices| model_price(prices, &model)),
        })
    }

    fn add(
        &mut self,
        t: &mut Thread,
        step: &Step,
        row: Row,
        call: &str,
        price: Option<&ModelPrice>,
    ) -> Result<()> {
        if let Some(usage) = &step.usage {
            t.spend.push(Spend {
                time: step.time,
                model: t.model,
                input: usage.input.unwrap_or(0),
                tokens: usage.total.unwrap_or(0),
                usd: price.and_then(|price| Some(price.estimate(usage)?.usd())),
            });
        }
        let mark = match (step.kind, step.author) {
            (Kind::Prompt, Some(Author::Person))
                if &*self.snapshot.name(step.label)? == CLAUDE_QUEUED =>
            {
                Some(Mark::Queued)
            }
            (Kind::Prompt, Some(author)) => Mark::prompt(author),
            (Kind::Prompt, None) => self.rows.prompt(t.app, &row.path, row.pos).0,
            (kind, _) => {
                let tool = match kind.is_tool() {
                    true => self.names.stored(self.snapshot, step.label)?,
                    false => 0,
                };
                let label = self.snapshot.name(step.label)?;
                Mark::of(t.app, kind.label(), &label, || tool)
            }
        };
        let Some(mark) = mark else { return Ok(()) };
        let known = t.track.prompts.len();
        t.add(step.time, row.clone(), mark, call);
        if t.track.prompts.len() > known {
            t.unread.push((known, row));
        }
        Ok(())
    }
}

/// The rows of a session, told from its events alone.
#[derive(Default)]
struct Order {
    row: i64,
    time: Option<i64>,
    /// From the row before to this one. 0 when there is none before.
    span: i64,
}
impl Order {
    /// The replies and calls of an answer follow its usage in the same row, and then they have its time.
    fn next(&mut self, step: &Step) {
        let joins = step.kind.is_tool() || step.kind == Kind::Reply;
        if self.row > 0 && joins && self.time == Some(step.time) {
            return;
        }
        self.row += 1;
        self.span = self.time.map_or(0, |before| step.time - before);
        self.time = Some(step.time);
    }
}

/// Read what the store leaves out about everything a thread did after `since`: what each call does,
/// and when the model stopped thinking and began to write. Calls that failed or took `long` can be
/// told apart on the page, so they also get words. Returns the program of each call that runs one.
/// A history keeps the rest with its events, and then only the words and the programs are read.
pub(super) fn classify(
    t: &mut Thread,
    names: &Names,
    since: i64,
    long: Option<i64>,
    rows: &mut Rows,
) -> Vec<(usize, String)> {
    let (here, hinted) = (t.here, t.hinted);
    let Track { replies, calls, .. } = &mut t.track;
    let mut streams = HashMap::new();
    let mut programs = Vec::new();
    for (i, call) in calls.iter_mut().enumerate() {
        if call.end.is_some_and(|end| end < since) {
            continue;
        }
        let tool = &names[call.tool];
        let wide = |long| call.end.is_none_or(|end| end - call.start >= long);
        let told = long.is_some_and(|long| call.failed == Some(true) || wide(long));
        // Only the words of a call and the program of a command are not in the store.
        let named = Work::named(tool).is_some();
        let reads = !hinted || here && (told || long.is_some() && !named);
        let row = reads.then(|| rows.call(t.app, &call.row, &call.id));
        let (input, stream) = row.flatten().unzip();
        streams.insert(i, stream.flatten());
        if told {
            call.words = (input.as_ref()).map_or_else(String::new, |input| words(tool, input));
        }
        let task = Task::of(tool, input.as_ref());
        let kept = call.row.hint.kept.work.map(Task::from_kept);
        let known = kept.as_ref().unwrap_or(&task);
        (call.work, call.edits) = (known.work, known.edits);
        programs.extend(task.program.map(|name| (i, name)));
    }
    for reply in replies.iter_mut().filter(|r| r.end >= since) {
        if hinted {
            divide(t.app, reply);
            continue;
        }
        match t.app {
            App::Claude => {
                for part in &mut reply.parts {
                    if let What::Call(i) = part.what {
                        let stream = streams.get(&i).copied().flatten();
                        part.from = stream.map(|ms| part.end - ms);
                    }
                }
            }
            App::Codex => {
                for part in &mut reply.parts {
                    part.from = rows.thought(&part.row);
                }
            }
            App::Agy => share(reply, rows),
        }
    }
    programs
}

fn divide(app: App, reply: &mut Reply) {
    if app != App::Agy {
        for part in &mut reply.parts {
            part.from = part.row.hint.kept.began.map(|ms| part.end - ms);
        }
        return;
    }
    // The reader of the logs did not know yet when the answer ends, so it divided the time before it.
    // The shares are the same.
    let (start, length) = (reply.start, reply.end - reply.start);
    reply.whole = reply.parts.iter().any(|part| part.what != What::Thinking);
    for part in &mut reply.parts {
        let Hint { kept, span } = part.row.hint;
        let (Some(began), true) = (kept.began, span > 0) else {
            continue;
        };
        let time = |left: i64| start + length * (span - left).clamp(0, span) / span;
        part.from = Some(time(began));
        part.end = time(kept.ended.unwrap_or(0));
        reply.whole = false;
    }
}

/// agy has one time for a whole answer, so its parts share that time by their length.
fn share(reply: &mut Reply, rows: &mut Rows) {
    let lengths = (reply.parts.first()).and_then(|part| rows.lengths(&part.row));
    let Some((thinking, parts)) = lengths else {
        return;
    };
    let all = (thinking + parts.iter().sum::<i64>()).max(1);
    let mut done = thinking;
    let time = |done: i64| reply.start + (reply.end - reply.start) * done / all;
    for (part, length) in reply.parts.iter_mut().zip(parts) {
        part.from = Some(time(done));
        done += length;
        part.end = time(done);
    }
}

/// The session at the top of each thread's chain of parents.
pub(super) fn roots(threads: &[Thread]) -> Vec<usize> {
    let ids: HashMap<_, _> = threads
        .iter()
        .enumerate()
        .map(|(i, t)| (t.session, i))
        .collect();
    let up = |i: usize| ids.get(&threads[i].parent?).copied();
    (0..threads.len())
        .map(|i| {
            // The bound also ends a chain that loops.
            std::iter::successors(Some(i), |&i| up(i))
                .take(16)
                .last()
                .unwrap_or(i)
        })
        .collect()
}
