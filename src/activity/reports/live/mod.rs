//! What every session is doing now. The store has the timing, the end of each transcript the words,
//! and the past week tells what is late.
//!
//! ```text
//! store --Loader--> Thread --Logs--> Thread + About --step--> Step --State--> Lane      what it does now
//!                       `--pieces--> Strand --cells, tips, turns, totals--> Timeline    its time axis
//!                                        `-------------sums-------------> Sums        all of them
//! ```
//!
//! A session of another computer gets its state from the record that its computer sent, and its time
//! axis from its events alone. `together` has the list of both.
mod bars;
mod command;
mod elsewhere;
pub(crate) use elsewhere::behind;
mod logs;
mod record;
pub(crate) use record::Record;
mod states;
pub(crate) use states::{States, Status};
mod rows;
pub(crate) use rows::history_hints;
mod state;
mod sums;
pub(super) mod tail;
pub(crate) use tail::codex_names;
mod threads;
mod tips;
mod together;
pub(crate) use together::{Computer, Now, island};
mod total;
mod track;
mod usage;
mod usual;
mod waits;
mod work;
pub use state::{Known, Usual};
pub use usual::{UsualScope, usual};

use super::{Prices, parts, report_lost};
use crate::{
    activity::adapters::App,
    history::{
        service,
        store::read::{Reach, Snapshot},
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result, ensure};
use bars::{Axis, Cell, Family, Strand, cells, time};
use elsewhere::{Everyone, Told};
use logs::{About, Logs};
use rows::Rows;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use state::{Clock, Facts, Group, Session, State};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};
use tail::Tail;
use threads::{Loader, Thread, roots};
use tips::{Pause, Subject, Tip, tips};
use together::{Lane, Place};
use total::{Total, totals};
use track::Track;
use waits::{Piece, WAITS, Wait, pieces, split};
use work::Work;

const COLUMNS: i64 = 60;
/// An open row has a line for this many subagents.
const AGENTS: usize = 8;

fn column(minutes: i64) -> Result<i64> {
    ensure!(
        (1..=LiveScope::MAX_MINUTES).contains(&minutes),
        "Expected a time axis of up to 24 hours"
    );
    Ok(minutes * 60_000 / COLUMNS)
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LiveScope {
    pub minutes: i64,
    /// The island follows four hours of sessions for alerts, independently of the chart range.
    pub island: bool,
    pub prices: Option<Prices>,
    /// Whether to tell what each session did on the time axis and used, not only what it does now.
    /// That is most of the work.
    pub bars: bool,
    /// How wide the time axis is on the page, in points. The bars show no more than fits there.
    pub width: f64,
    /// The sessions whose rows are open, as `app/thread`. None opens every row.
    pub open: Option<HashSet<String>>,
    /// Tell also what the sessions of this many minutes do, for other computers. Only the resident
    /// process asks for that.
    pub records: Option<i64>,
}

impl LiveScope {
    pub const MAX_MINUTES: i64 = 24 * 60;
    /// How long the island lists a session and the badge counts it, in milliseconds.
    pub(crate) const ISLAND: i64 = 4 * 3_600_000;
    /// Monitor presets and the lengths measured for comparison with the past week.
    pub const WINDOWS: [i64; 5] = [60, 2 * 60, 4 * 60, 8 * 60, Self::MAX_MINUTES];
}

impl Default for LiveScope {
    fn default() -> Self {
        Self {
            minutes: 0,
            island: false,
            prices: None,
            bars: true,
            width: 0.,
            open: None,
            records: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Done,
    Limit,
    Error,
    Model,
    Tool,
    /// A call that lasts as long as the subagents it runs.
    Agents,
    Question,
    Approval,
}

#[derive(Clone)]
struct Step {
    doing: Doing,
    since: i64,
    tool: String,
    detail: String,
    /// The transcript would show that the tool started, and it does not.
    held: bool,
}

fn step(t: &Thread, tail: Option<&Tail>, logged: bool, names: &[String]) -> Step {
    let words = |id: &str| tail.and_then(|v| v.call(id)).map(|n| n.text.clone());
    let plain = |doing, since, detail| Step {
        doing,
        since,
        tool: String::new(),
        detail,
        held: false,
    };
    let Some(turn) = t.track.turn() else {
        let end = tail.and_then(|v| v.end.as_ref());
        let since = t.track.turns.last().and_then(|t| t.end);
        return match end {
            Some(end) => plain(end.doing, end.time, end.text.clone()),
            // Nothing in the window, but the last turn never ended: it waits for its subagents.
            None if since.is_none() => plain(Doing::Agents, t.track.last, String::new()),
            None => plain(Doing::Done, since.unwrap_or(t.track.last), String::new()),
        };
    };
    if let Some(call) = t.track.open() {
        let tool = names[call.tool].clone();
        let doing = match Work::named(&tool) {
            _ if call.asked.is_some() => Doing::Approval,
            Some(Work::Ask) => Doing::Question,
            Some(Work::Agents) => Doing::Agents,
            _ => Doing::Tool,
        };
        return Step {
            doing,
            since: call.asked.unwrap_or(call.start),
            detail: words(&call.id).unwrap_or_default(),
            held: tail.is_some_and(|v| v.held(&call.id, logged)),
            tool,
        };
    }
    let last = t.track.calls.iter().filter(|c| c.start >= turn.start);
    let after = last.max_by_key(|c| c.end).map(|c| {
        words(&c.id)
            .filter(|w| !w.is_empty())
            .unwrap_or_else(|| names[c.tool].clone())
    });
    plain(Doing::Model, t.track.waiting(), after.unwrap_or_default())
}

/// What a session and its subagents did and used in one turn.
#[derive(Serialize)]
struct Turn {
    start: i64,
    end: Option<i64>,
    responses: usize,
    tools: usize,
    failed: usize,
    /// Milliseconds by what it waited for.
    split: [i64; WAITS],
    #[serde(flatten)]
    total: Total,
}

#[derive(Serialize)]
struct Timeline {
    /// agy has one time for a whole answer, so its parts share that time by their length.
    estimated: bool,
    /// Since the session started, with its subagents.
    #[serde(flatten)]
    total: Total,
    /// When you wrote, and the first line.
    prompts: Vec<(i64, String)>,
    /// The turns on the time axis. The first one can have ended before.
    turns: Vec<Turn>,
    cells: Vec<Cell>,
    /// When a call of the session itself failed.
    failures: Vec<i64>,
    /// Since when it is your turn or the session is in error.
    rest: Option<i64>,
    /// The names of the subagents that run or did something on the time axis.
    subagents: Vec<String>,
    /// From when to when each of them worked.
    crew: Vec<(i64, Option<i64>)>,
    tips: Vec<Tip>,
    /// None unless the row is open.
    detail: Option<Detail>,
}

#[derive(Serialize)]
struct Detail {
    /// Thinking, writing, editing and running.
    kinds: Vec<Line>,
    agents: Vec<Agent>,
    /// How many subagents have no line.
    hidden: usize,
}

#[derive(Serialize)]
struct Line {
    /// Milliseconds on the time axis.
    time: i64,
    /// Set where something goes on now.
    state: Option<State>,
    tips: Vec<Tip>,
}

#[derive(Serialize)]
struct Agent {
    id: String,
    name: String,
    #[serde(flatten)]
    line: Line,
    cells: Vec<Cell>,
    failures: Vec<i64>,
}

/// Whether a person started the turn.
fn prompted(track: &Track, turn: &track::Turn) -> bool {
    let start = turn.start..=turn.start + 1000;
    track.prompts.iter().any(|p| start.contains(&p.0))
}

/// The turns of the first of these threads from the `first`th on. The others are its subagents, and
/// they count toward the turn in which they work. A turn that still runs is known up to `seen`.
fn turns(family: &[(&Thread, Vec<Piece>)], first: usize, seen: i64) -> Vec<Turn> {
    let t = family[0].0;
    let turns = &t.track.turns[first..];
    let ends = turns.iter().skip(1).map(|t| t.start).chain([i64::MAX]);
    let turn = |(turn, end): (&track::Turn, i64)| {
        let mut v = Turn {
            start: turn.start,
            end: turn.end,
            responses: 0,
            tools: 0,
            failed: 0,
            split: split(
                family.iter().flat_map(|(_, pieces)| pieces),
                turn.start,
                turn.end.unwrap_or(seen),
            ),
            total: Total::default(),
        };
        for (t, _) in family {
            let first = t.spend.partition_point(|u| u.time < turn.start);
            for u in t.spend[first..].iter().take_while(|u| u.time < end) {
                v.responses += 1;
                v.total.add(u.tokens, u.usd);
            }
            let calls = &t.track.calls;
            let first = calls.partition_point(|c| c.start < turn.start);
            for c in calls[first..].iter().take_while(|c| c.start < end) {
                v.tools += 1;
                v.failed += (c.failed == Some(true)) as usize;
            }
        }
        v
    };
    turns.iter().zip(ends).map(turn).collect()
}

struct Found<'a> {
    threads: &'a [Thread],
    about: &'a [About],
    names: &'a [String],
    /// The versions of Claude Code that log when a tool starts.
    logged: HashSet<String>,
    clock: Clock,
    listed: i64,
    usual: Option<&'a Usual>,
}

impl Found<'_> {
    fn step(&self, k: usize, root: bool) -> Step {
        let tail = self.about[k].tail.as_ref();
        let logged = root && tail.is_some_and(|v| self.logged.contains(&v.version));
        step(&self.threads[k], tail, logged, self.names)
    }

    fn facts<'b>(&'b self, k: usize, step: &'b Step) -> Facts<'b> {
        let t = &self.threads[k];
        Facts {
            app: t.app.label(),
            model: &self.names[t.model],
            step,
        }
    }

    fn subagent(&self, k: usize, step: &Step) -> Option<State> {
        let runs = self.threads[k].track.turn().is_some();
        runs.then(|| State::subagent(&self.facts(k, step), self.clock, self.usual))
    }

    /// The session `i` with its subagents `kids`, and the session itself where one of them speaks for
    /// it.
    fn session(
        &self,
        i: usize,
        step: &Step,
        kids: &[usize],
        mark: Option<i64>,
    ) -> (State, Option<State>) {
        let running = kids.iter().filter_map(|&k| {
            let state = self.subagent(k, &self.step(k, false))?;
            Some((&*self.about[k].name, state))
        });
        let mut running: Vec<_> = running.collect();
        running.sort_by_key(|(_, state)| Reverse(state.since));
        let tail = self.about[i].tail.as_ref();
        let track = &self.threads[i].track;
        let session = Session {
            facts: self.facts(i, step),
            prompted: (track.turns.last()).is_some_and(|turn| prompted(track, turn)),
            background: tail.map_or(0, |v| v.background.len()),
            // Only while the agent is still on it.
            retry: tail
                .and_then(|v| v.retry.as_ref())
                .filter(|r| r.time >= step.since)
                .map(|r| [r.attempt, r.limit]),
            running,
        };
        State::session(session, self.clock, self.usual, mark)
    }

    fn record(&self, v: &Judged, lane: &Lane<Timeline>, last: i64) -> Record {
        let agent = |&k: &usize| {
            let state = self.subagent(k, &self.step(k, false))?;
            Some(record::Agent {
                id: self.threads[k].id.clone(),
                name: self.about[k].name.clone(),
                step: state.step(),
            })
        };
        let record = Record {
            client: lane.app.clone(),
            session: lane.thread.clone(),
            first: lane.first,
            last,
            project: lane.project.clone(),
            model: lane.model.clone(),
            context: lane.context,
            compaction: lane.compaction,
            title: lane.title.clone(),
            branch: lane.branch.clone(),
            turn: lane.turn,
            step: v.state.step(),
            ..Record::default()
        };
        record.with_agents(v.kids.iter().filter_map(agent).collect())
    }
}

struct Judged {
    /// Its thread, and those of its subagents.
    i: usize,
    kids: Vec<usize>,
    step: Step,
    state: State,
    /// What the session does itself while one of its subagents speaks for it.
    own: Option<State>,
    /// Nothing is known of the session after this moment.
    seen: i64,
}

struct Timelines<'a> {
    found: &'a Found<'a>,
    axis: Axis,
    pieces: Vec<Vec<Piece>>,
    totals: HashMap<usize, Total>,
}

impl<'a> Timelines<'a> {
    fn new(
        found: &'a Found,
        snapshot: &Snapshot,
        roots: &[usize],
        axis: Axis,
        prices: Option<&parts::Prices>,
    ) -> Result<Self> {
        Ok(Self {
            found,
            axis,
            pieces: found.threads.iter().map(|t| pieces(&t.track)).collect(),
            totals: totals(snapshot, found.threads, roots, prices)?,
        })
    }

    fn strand(&self, k: usize, step: &Step, axis: &Axis) -> Strand<'a> {
        Strand::new(&self.found.threads[k].track, &self.pieces[k], step, axis)
    }

    fn family<'b>(&'b self, snapshot: &Snapshot, v: &'b Judged) -> Result<Family<'b>> {
        let t = &self.found.threads[v.i];
        let track = &t.track;
        let axis = self.axis.until(v.seen);
        let kids = v
            .kids
            .iter()
            .map(|&k| self.strand(k, &self.found.step(k, false), &axis));
        let kids = kids.filter(|strand| !strand.bits.is_empty());
        let turns = &track.turns[track.first(self.axis.start)..];
        Ok(Family {
            app: t.app.label(),
            state: &v.state,
            first: snapshot.session(t.session)?.first,
            strands: std::iter::once(self.strand(v.i, &v.step, &axis))
                .chain(kids)
                .collect(),
            turns,
            prompted: turns.iter().map(|turn| prompted(track, turn)).collect(),
        })
    }

    fn timeline(&self, v: &Judged, family: &Family, open: bool) -> Timeline {
        let Self { found, .. } = self;
        let axis = &self.axis.until(v.seen);
        let threads = found.threads;
        // A call that waits for the user does not run.
        let spent = |k: usize| {
            let step = found.step(k, k == v.i);
            let until = (step.held || step.doing == Doing::Approval).then_some(step.since);
            let until = |p: &Piece| Piece {
                end: p.end.or(until),
                ..*p
            };
            (&threads[k], self.pieces[k].iter().map(until).collect())
        };
        let all: Vec<_> = (std::iter::once(v.i).chain(v.kids.iter().copied()))
            .map(spent)
            .collect();
        let track = &threads[v.i].track;
        let strands = &family.strands;
        let kids = self.kids(v);
        let crew = family.crew();
        let pauses = Pause::all(family, found.listed);
        let subject = Subject {
            strands,
            state: Some(&v.state),
            pauses: &pauses,
            crew: &crew,
            ..Subject::default()
        };
        Timeline {
            estimated: threads[v.i].app == App::Agy,
            total: self.totals[&v.i],
            prompts: track.prompts.clone(),
            turns: turns(&all, track.first(axis.start), v.seen),
            cells: cells(strands, axis),
            failures: strands[0].failures(axis),
            rest: Pause::rest(&pauses),
            tips: tips(&subject, found.names, axis),
            subagents: kids
                .iter()
                .map(|(k, _)| found.about[*k].name.clone())
                .collect(),
            crew,
            detail: open.then(|| self.detail(v, strands, kids, axis)),
        }
    }

    fn kids(&self, v: &Judged) -> Vec<(usize, Step)> {
        let start = self.axis.start;
        let track = |k: usize| &self.found.threads[k].track;
        let shown = |&k: &usize| {
            let track = track(k);
            let mut ends = track.calls.iter().map(|call| call.end);
            track.turn().is_some()
                || track.replies.iter().any(|reply| reply.end >= start)
                || ends.any(|end| end.is_none_or(|end| end >= start))
        };
        let kids = v.kids.iter().copied().filter(shown);
        let mut kids: Vec<_> = kids.map(|k| (k, self.found.step(k, false))).collect();
        kids.sort_by_key(|(k, step)| (track(*k).turn().is_none(), Reverse(step.since)));
        kids
    }

    fn detail(
        &self,
        v: &Judged,
        strands: &[Strand],
        mut kids: Vec<(usize, Step)>,
        axis: &Axis,
    ) -> Detail {
        let Self { found, .. } = self;
        let mut time = time(strands, axis);
        // Until an answer is complete, it counts as thinking.
        time[Wait::Think as usize] += std::mem::take(&mut time[Wait::Answer as usize]);
        let quiet = v.state.group == Group::Quiet;
        let own = (!quiet).then(|| v.own.as_ref().unwrap_or(&v.state));
        let kind = |wait: Wait| {
            let state = own.filter(|own| own.wait() == Some(wait));
            let subject = Subject {
                strands,
                only: Some(wait),
                state,
                ..Subject::default()
            };
            Line {
                time: time[wait as usize] as i64,
                state: state.cloned(),
                tips: tips(&subject, found.names, axis),
            }
        };

        let hidden = kids.len().saturating_sub(AGENTS);
        kids.truncate(AGENTS);
        let agent = |(k, step): (usize, Step)| {
            let strands = [self.strand(k, &step, axis)];
            let state = found.subagent(k, &step);
            let subject = Subject {
                strands: &strands,
                state: state.as_ref(),
                pauses: &Pause::of(&strands[0]),
                ..Subject::default()
            };
            Agent {
                id: found.threads[k].id.clone(),
                name: found.about[k].name.clone(),
                cells: cells(&strands, axis),
                failures: strands[0].failures(axis),
                line: Line {
                    time: self::time(&strands, axis).iter().sum::<f64>() as i64,
                    tips: tips(&subject, found.names, axis),
                    state,
                },
            }
        };
        Detail {
            kinds: [Wait::Think, Wait::Write, Wait::Edit, Wait::Run]
                .map(kind)
                .into(),
            agents: kids.into_iter().map(agent).collect(),
            hidden,
        }
    }
}

fn id(t: &Thread) -> String {
    format!("{}/{}", t.app.label(), t.id)
}

pub fn live(paths: &Paths, s: &LiveScope, active: bool, known: &Known) -> Result<Value> {
    live_at(paths, s, active, known, crate::infra::now())
}
fn live_at(paths: &Paths, s: &LiveScope, active: bool, known: &Known, now: i64) -> Result<Value> {
    let width = column(s.minutes)?;
    let reach = Reach::new(paths, "")?;
    let snapshot = Snapshot::open_for(paths, &reach)?;
    let (heartbeat, current) = service::heartbeat(snapshot.records(), active, now)?;
    let seen = super::known(heartbeat, active, now);
    let clock = Clock { now, seen };
    ensure!(
        !s.bars || (1. ..10_000.).contains(&s.width),
        "Expected the width of the time axis in points"
    );
    let axis = Axis::new(clock, s.minutes, s.width);
    let start = axis.start;

    let mut rows = Rows::new(paths);
    let prices = s.prices.as_ref().map(|prices| &prices.table);
    let mut loader = Loader::new(&snapshot, prices, &mut rows);
    let mut listed = if s.island {
        now - LiveScope::ISLAND
    } else {
        start
    };
    let shown = listed;
    if let Some(minutes) = s.records {
        column(minutes)?;
        listed = listed.min(now - minutes * 60_000);
        // Other computers tell what their sessions do. Here only their usage counts.
        loader.elsewhere = start;
    }
    let mut threads = loader.load(listed)?;
    loader.adopt(&mut threads)?;
    let mut names = loader.names;
    let roots = roots(&threads);
    let mut everyone = Everyone::new(known, &snapshot, &reach)?;
    everyone.claim(&snapshot, &mut threads, &roots)?;
    // The page tells what a whole turn took, even if it began before the time axis.
    let since = |&root: &usize| {
        let track = &threads[root].track;
        let turn = track.turns.get(track.first(start));
        turn.map_or(start, |t| t.start.min(start))
    };
    let since: Vec<_> = match s.bars {
        true => roots.iter().map(since).collect(),
        false => vec![now; roots.len()],
    };
    let mut about = Logs {
        paths,
        since: &since,
        // A shorter call is thinner than two points on the time axis.
        long: Some((now - start) / 240),
    }
    .read(&mut threads, &mut names, &roots);
    everyone.describe(&snapshot, &mut threads, &roots, &mut about)?;
    let names = names.list;
    // What other computers are told must not change what this one shows.
    let recent = (threads.iter().zip(&roots)).filter(|(t, _)| t.track.last >= shown);
    let recent: HashSet<_> = recent.map(|(_, root)| *root).collect();
    let vouches = about
        .iter()
        .zip(&roots)
        .filter(|(_, root)| recent.contains(root));
    let found = Found {
        threads: &threads,
        about: &about,
        names: &names,
        // One session that logs when its tools start vouches for every session of the same version.
        // Subagents never log it.
        logged: (vouches.filter_map(|(a, _)| a.tail.as_ref()))
            .filter(|v| !v.started.is_empty())
            .map(|v| v.version.clone())
            .collect(),
        clock,
        listed,
        usual: known.usual.as_ref(),
    };
    let judge = |i: usize| -> Result<(Judged, Option<Told>)> {
        let kids: Vec<_> = (0..threads.len())
            .filter(|&k| k != i && roots[k] == i)
            .collect();
        let t = &threads[i];
        let step = found.step(i, true);
        let outcome = snapshot.session(t.session)?.outcome;
        let told = everyone.told(i, outcome, t.track.last, seen);
        if let Some(told) = told {
            let judged = Judged {
                i,
                kids,
                step: told.step.clone().unwrap_or(step),
                // Its record does not say what the session does beside a subagent that speaks for it.
                own: (!told.state.subagent.is_empty()).then(|| State::ended(0, t.track.last)),
                state: told.state.clone(),
                seen: told.seen,
            };
            return Ok((judged, Some(told)));
        }
        let mark = known.marks.get(&id(t));
        let (state, own) = found.session(i, &step, &kids, mark.copied());
        let judged = Judged {
            i,
            kids,
            step,
            state,
            own,
            seen,
        };
        Ok((judged, None))
    };
    let judged = (0..threads.len()).filter(|i| roots[*i] == *i).map(judge);
    let judged: Vec<_> = judged.collect::<Result<_>>()?;

    let mut timelines = Vec::new();
    let mut time = None;
    if s.bars {
        let all = Timelines::new(&found, &snapshot, &roots, axis, prices)?;
        let families = judged.iter().map(|(v, _)| all.family(&snapshot, v));
        let families = families.collect::<Result<Vec<_>>>()?;
        for ((v, _), family) in judged.iter().zip(&families) {
            let open = (s.open.as_ref()).is_none_or(|open| open.contains(&id(&threads[v.i])));
            timelines.push(all.timeline(v, family, open));
        }
        // What holds up the sessions of this computer, and which of its programs take long.
        let own = judged
            .iter()
            .zip(families)
            .filter(|((_, told), _)| told.is_none());
        let own: Vec<_> = own.map(|(_, family)| family).collect();
        let sums = sums::sums(&own, &names, found.usual, width, &axis, clock.stale());
        time = Some(sums);
    }
    let mut timelines = timelines.into_iter();

    let mut lanes = Vec::new();
    let mut records = Vec::new();
    for (v, told) in judged {
        let (i, t) = (v.i, &threads[v.i]);
        let timeline = timelines.next();
        if told.is_some() && s.records.is_some() {
            continue;
        }
        if let Some(Told {
            computer,
            record: Some(record),
            ..
        }) = told
        {
            lanes.push(Lane::told(computer, record, timeline));
            continue;
        }
        let running = (v.kids.iter()).filter(|&&k| threads[k].track.turn().is_some());
        let model = names[t.model].clone();
        let lane = Lane {
            app: t.app.label().into(),
            thread: t.id.clone(),
            title: about[i].name.clone(),
            project: t.project.to_string(),
            branch: about[i].branch.clone(),
            first: snapshot.session(t.session)?.first,
            context: t.spend.last().map_or(0, |u| u.input),
            compaction: (found.usual).and_then(|usual| usual.compaction(t.app.label(), &model)),
            model,
            state: v.state.clone(),
            turn: t.track.turns.last().map(|turn| (turn.start, turn.end)),
            running: running.count(),
            timeline,
            place: told.as_ref().map(|told| Place::of(told.computer, None)),
        };
        if told.is_none() {
            let last = v.kids.iter().map(|&k| threads[k].track.last);
            let last = last.fold(t.track.last, i64::max);
            records.push(found.record(&v, &lane, last));
            if s.records.is_some() && last < now - LiveScope::ISLAND {
                continue;
            }
        }
        lanes.push(lane);
    }
    if s.records.is_none() {
        for (computer, record) in everyone.ahead(&threads, listed) {
            lanes.push(Lane::told(computer, record, None));
        }
    }
    let own = everyone
        .now
        .computers
        .iter_mut()
        .find(|computer| computer.here);
    if let Some(own) = own {
        // The resident process also knows sessions from before the time axis.
        own.sessions.retain(|old| old.last < listed);
        own.sessions.extend(records.iter().cloned());
        (own.as_of, own.stale) = (Some(seen), clock.stale());
        for lane in lanes.iter_mut().filter(|lane| lane.place.is_none()) {
            lane.place = Some(Place::of(own, None));
        }
    }
    everyone.now.settle(&known.marks);
    together::sort(&mut lanes);

    // Columns sit on fixed clock steps, so a finished one keeps its height while it moves left.
    let mut columns = BTreeMap::<(i64, usize), Total>::new();
    let spend = threads.iter().flat_map(|t| &t.spend);
    for u in spend.filter(|u| u.time >= start) {
        let column = columns.entry((u.time / width, u.model)).or_default();
        column.add(u.tokens, u.usd);
    }
    let usage = s.bars.then(|| {
        let timelines = lanes.iter().filter_map(|lane| lane.timeline.as_ref());
        let sessions: Vec<_> = timelines.map(|timeline| timeline.total).collect();
        let levels = found.usual.and_then(|usual| usual.levels(s.minutes));
        usage::usage(&columns, &names, &sessions, levels, width, prices.is_some())
    });
    let columns: Vec<_> = (columns.into_iter())
        .map(|((at, model), v)| (at * width, &names[model], v.tokens))
        .collect();
    let mut result = json!({
        "active": active,
        "needsRestart": active && !current,
        "heartbeat": heartbeat,
        "now": now,
        "seen": seen,
        "start": start,
        "lanes": lanes,
        "time": time,
        "usage": usage,
        "columns": columns,
    });
    let report = result.as_object_mut().context("Expected a report")?;
    everyone.now.describe(report);
    report.insert("behind".into(), json!(behind(paths, &snapshot, seen)?));
    if s.records.is_some() {
        report.insert("records".into(), json!(records));
    }
    report_lost(&snapshot, &mut result)?;
    Ok(result)
}
