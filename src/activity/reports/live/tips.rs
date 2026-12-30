//! What the pointer reads anywhere on the time axis: one step, the steps that share a column, or why
//! nothing happened. Worked out once per report, so that a page only has to look it up.
//!
//! ```text
//! steps, pauses, state --> moments at which the reading can change --> Reading --equal neighbors--> Tip
//! ```
use super::{
    super::words::{action_name, count_label},
    bars::{Axis, COLUMN, Family, Strand, WIDE, columns},
    state::{Group, QUIET, State},
    track::Call,
    waits::{ALL, Time, Wait},
    work::Work,
};
use serde::Serialize;
use std::{collections::HashMap, slice};

/// A step counts when it is this close to the pointer, in points. Many are thinner than that.
const NEAR: f64 = 2.;
/// The steps of a single thread that are too short to stand alone are read together, in points.
const TOGETHER: f64 = 8.;

/// What the pointer reads between two moments.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(super) struct Tip {
    from: i64,
    /// None for the last one. It counts until there is a new report.
    to: Option<i64>,
    /// The time that it is about. No start when that is older than the turns in the report, and no
    /// end while it goes on.
    start: Option<i64>,
    end: Option<i64>,
    /// Set for a single step.
    #[serde(skip_serializing_if = "Option::is_none")]
    wait: Option<Wait>,
    /// The percent of each kind, for steps that share a column.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parts: Vec<(Wait, u8)>,
    #[serde(skip_serializing_if = "str::is_empty")]
    title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lines: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    failures: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reason {
    Prompt,
    Answer,
    Other,
    /// It is your turn, or the last request failed. These two still go on.
    Yours,
    Failed,
}

/// A time in which a session does nothing itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pause {
    /// None when it began before the turns in the report.
    start: Option<i64>,
    /// None while it goes on.
    end: Option<i64>,
    reason: Reason,
}
impl Pause {
    /// Those of a session. Turns older than `listed` are not in the report.
    pub(super) fn all(family: &Family, listed: i64) -> Vec<Self> {
        let mut pauses = Self::of(&family.strands[0]);
        pauses.extend(Self::between(family, listed));
        pauses
    }

    /// Since when it is your turn or the session is in error, by all of its pauses.
    pub(super) fn rest(all: &[Self]) -> Option<i64> {
        let last = all.last()?;
        matches!(last.reason, Reason::Yours | Reason::Failed).then_some(last.start)?
    }

    /// Subagents and questions hold up the turn of a thread.
    pub(super) fn of(strand: &Strand) -> Vec<Self> {
        let pause = |call: &Call| {
            let reason = match call.work {
                Work::Agents => Reason::Other,
                Work::Ask => Reason::Answer,
                _ => return None,
            };
            Some(Self {
                start: Some(call.start),
                end: call.end,
                reason,
            })
        };
        let calls = strand.track.calls.iter();
        let calls = calls.filter(|call| call.end.is_none_or(|end| end > call.start));
        calls.filter_map(pause).collect()
    }

    /// Between the turns, and after the last one.
    fn between(family: &Family, listed: i64) -> Vec<Self> {
        let Family { state, turns, .. } = *family;
        let mut pauses = Vec::new();
        let mut add = |start: Option<i64>, end: Option<i64>, reason| {
            if end.is_none_or(|end| start.is_none_or(|start| start < end)) {
                pauses.push(Self { start, end, reason });
            }
        };
        if let (Some(turn), Some(true)) = (turns.first(), family.prompted.first()) {
            let first = Some(family.first).filter(|first| *first >= listed);
            add(first, Some(turn.start), Reason::Prompt);
        }
        for ((turn, next), prompted) in (turns.iter())
            .zip(turns.iter().skip(1))
            .zip(family.prompted.iter().skip(1))
        {
            let reason = match prompted {
                true => Reason::Prompt,
                false => Reason::Other,
            };
            add(turn.end.or(Some(next.start)), Some(next.start), reason);
        }
        let Some(end) = turns.last().and_then(|turn| turn.end) else {
            return pauses;
        };
        if !state.subagent.is_empty() || !state.is_over() {
            add(Some(end), None, Reason::Other);
        } else if state.group == Group::Quiet {
            add(Some(end), Some(end + QUIET), Reason::Prompt);
        } else if state.is_failed() {
            add(Some(end), None, Reason::Failed);
        } else {
            add(Some(end), None, Reason::Yours);
        }
        pauses
    }
}

/// What a row or a line of an open one is about.
#[derive(Default)]
pub(super) struct Subject<'a> {
    pub strands: &'a [Strand<'a>],
    pub only: Option<Wait>,
    pub state: Option<&'a State>,
    /// The first one that covers a moment counts.
    pub pauses: &'a [Pause],
    /// From when to when each subagent worked.
    pub crew: &'a [(i64, Option<i64>)],
}

/// What is under the pointer, before it is put in words.
#[derive(Clone, Copy, PartialEq)]
enum Reading {
    /// The state of the session itself, since it needs the user or stalled.
    Stuck,
    /// A step, by its thread and number.
    One(usize, usize),
    /// The steps in one column.
    Many(i64),
    /// A pause, and whether subagents work at this moment.
    Pause(usize, bool),
    Nothing,
}

pub(super) fn tips(subject: &Subject, names: &[String], axis: &Axis) -> Vec<Tip> {
    let Subject {
        strands,
        only,
        state,
        pauses,
        crew,
    } = *subject;
    let Axis { start, seen, .. } = *axis;
    if seen <= start {
        return Vec::new();
    }
    let near = axis.length(NEAR);
    let wide = axis.length(WIDE);
    let step = axis.length(if strands.len() > 1 { COLUMN } else { TOGETHER });
    let shows = |wait: Wait| {
        only.is_none_or(|only| wait == only || only == Wait::Think && wait == Wait::Answer)
    };
    let bits: Vec<Vec<_>> = (strands.iter())
        .map(|s| {
            (s.bits.iter().enumerate())
                .filter(|(_, bit)| shows(bit.wait))
                .collect()
        })
        .collect();
    let stuck = state
        .filter(|state| state.is_stuck())
        .map(|state| state.since);
    let until = |end: Option<i64>| end.unwrap_or(i64::MAX);

    let mut moments = vec![start];
    for (_, bit) in bits.iter().flatten() {
        moments.extend([bit.start - near, bit.start, bit.end, bit.end + near + 1]);
    }
    let pause_ends = pauses.iter().map(|p| (p.start.unwrap_or(start), p.end));
    for (start, end) in pause_ends.chain(crew.iter().copied()) {
        moments.extend([start, until(end).saturating_add(1)]);
    }
    moments.extend(stuck);
    moments.extend((start.div_euclid(step) + 1..=seen.div_euclid(step)).map(|id| id * step));
    moments.retain(|moment| (start..seen).contains(moment));
    moments.sort_unstable();
    moments.dedup();

    let first = start.div_euclid(step) * step;
    let sums: HashMap<i64, Time> = columns(strands, step, first, seen).into_iter().collect();
    let mut threads = HashMap::<i64, usize>::new();
    for strand in strands {
        for (id, _) in columns(slice::from_ref(strand), step, first, seen) {
            *threads.entry(id).or_default() += 1;
        }
    }
    // For each thread, the first step that is still near, the first one that is not over, and the
    // first one that is not near yet.
    let mut places = vec![[0; 3]; bits.len()];
    let mut readings = Vec::<(i64, Reading)>::new();
    for at in moments {
        let mut close = (0, None);
        let mut under = (0, None);
        for (k, (bits, [left, now, right])) in bits.iter().zip(&mut places).enumerate() {
            let skip = |place: &mut usize, over: &dyn Fn(i64, i64) -> bool| {
                while bits
                    .get(*place)
                    .is_some_and(|(_, bit)| over(bit.start, bit.end))
                {
                    *place += 1;
                }
            };
            skip(left, &|_, end| end + near < at);
            skip(now, &|_, end| end <= at);
            skip(right, &|start, _| start - near <= at);
            if right > left {
                close = (close.0 + *right - *left, Some((k, bits[*left])));
            }
            if let Some(bit) = bits.get(*now).filter(|(_, bit)| bit.start <= at) {
                under = (under.0 + 1, Some((k, *bit)));
            }
        }
        let alone = under
            .1
            .filter(|(_, (_, bit))| under.0 == 1 && bit.end - bit.start >= wide);
        let column = at.div_euclid(step);
        let pause = || {
            let covers = |p: &Pause| p.start.is_none_or(|v| v <= at) && at <= until(p.end);
            let i = pauses.iter().position(covers)?;
            let busy = crew
                .iter()
                .any(|(start, end)| *start <= at && at <= until(*end));
            Some(Reading::Pause(i, busy))
        };
        let reading = if stuck.is_some_and(|since| at >= since) {
            Reading::Stuck
        } else if let Some((k, (i, _))) = alone.or(close.1.filter(|_| close.0 == 1)) {
            Reading::One(k, i)
        } else if close.0 > 0 && sums.contains_key(&column) {
            Reading::Many(column)
        } else {
            pause().unwrap_or(Reading::Nothing)
        };
        if readings.last().is_none_or(|(_, last)| *last != reading) {
            readings.push((at, reading));
        }
    }

    let words = Words {
        subject,
        names,
        axis,
        step,
        sums,
        threads,
        calls: calls(strands, &readings, step, axis),
    };
    let ends = readings
        .iter()
        .skip(1)
        .map(|(at, _)| Some(*at))
        .chain([None]);
    (readings.iter().zip(ends))
        .filter(|((_, reading), _)| *reading != Reading::Nothing)
        .map(|(&(from, reading), to)| Tip {
            from,
            to,
            ..words.tell(reading)
        })
        .collect()
}

/// The calls in each column that is read as one. Subagents and questions are pauses.
fn calls<'a>(
    strands: &'a [Strand],
    readings: &[(i64, Reading)],
    step: i64,
    axis: &Axis,
) -> HashMap<i64, Vec<&'a Call>> {
    let ids = readings.iter().filter_map(|(_, reading)| match reading {
        Reading::Many(id) => Some(*id),
        _ => None,
    });
    let mut columns: HashMap<_, _> = ids.map(|id| (id, Vec::new())).collect();
    let (Some(&first), Some(&last)) = (columns.keys().min(), columns.keys().max()) else {
        return columns;
    };
    for call in strands.iter().flat_map(|s| &s.track.calls) {
        let end = call.end.unwrap_or(i64::MAX);
        if matches!(call.work, Work::Agents | Work::Ask)
            || end < axis.start
            || call.start > axis.seen
        {
            continue;
        }
        // One that only touches a column counts there too.
        let from = first.max((call.start - 1).div_euclid(step));
        for id in from..=last.min(end.div_euclid(step)) {
            if let Some(calls) = columns.get_mut(&id) {
                calls.push(call);
            }
        }
    }
    columns
}

struct Words<'a> {
    subject: &'a Subject<'a>,
    names: &'a [String],
    axis: &'a Axis,
    step: i64,
    sums: HashMap<i64, Time>,
    threads: HashMap<i64, usize>,
    calls: HashMap<i64, Vec<&'a Call>>,
}

impl Words<'_> {
    fn called(&self, call: &Call) -> String {
        match call.words.as_str() {
            "" => action_name(&self.names[call.tool]).into(),
            words => words.into(),
        }
    }

    fn broken(&self, call: &Call) -> String {
        self.called(call) + " · failed"
    }

    /// Everything but the place of the pointer.
    fn tell(&self, reading: Reading) -> Tip {
        match reading {
            Reading::Stuck => self.stuck(),
            Reading::One(k, i) => self.one(k, i),
            Reading::Many(id) => self.many(id),
            Reading::Pause(i, busy) => self.pause(&self.subject.pauses[i], busy),
            Reading::Nothing => Tip::default(),
        }
    }

    fn stuck(&self) -> Tip {
        let Some(state) = self.subject.state else {
            return Tip::default();
        };
        let mut lines = vec![state.summary.clone()];
        if state.is_stalled() {
            lines.push("No sign of progress".into());
        }
        Tip {
            start: Some(state.since),
            title: state.label.clone(),
            lines,
            ..Tip::default()
        }
    }

    fn one(&self, k: usize, i: usize) -> Tip {
        let strand = &self.subject.strands[k];
        let bit = strand.bits[i];
        let call = bit.call.map(|i| &strand.track.calls[i]);
        let failed = call.filter(|call| bit.wait == Wait::Run && call.failed == Some(true));
        let mut lines = Vec::new();
        if bit.end >= self.axis.seen && self.subject.state.is_some_and(|state| state.slow) {
            lines.push("Slower than usual".into());
        }
        if failed.is_none() && matches!(bit.wait, Wait::Write | Wait::Edit | Wait::Run) {
            lines.push(call.map_or("A reply".into(), |call| self.called(call)));
        }
        Tip {
            start: Some(bit.start),
            end: (!bit.open).then_some(bit.end),
            wait: Some(bit.wait),
            lines,
            failures: failed.map(|call| self.broken(call)).into_iter().collect(),
            ..Tip::default()
        }
    }

    fn many(&self, id: i64) -> Tip {
        let calls = &self.calls[&id];
        let mut lines = Vec::new();
        match calls.as_slice() {
            [] => (),
            [call] if call.failed == Some(true) => (),
            [call] => lines.push(self.called(call)),
            _ => {
                let mut tools = HashMap::<_, usize>::new();
                for call in calls {
                    *tools
                        .entry(action_name(&self.names[call.tool]))
                        .or_default() += 1;
                }
                let mut tools: Vec<_> = tools.into_iter().collect();
                tools.sort_by(|a, b| (b.1, a.0).cmp(&(a.1, b.0)));
                let mut list: Vec<_> = (tools.iter().take(3))
                    .map(|&(name, count)| times(name, count))
                    .collect();
                if tools.len() > 3 {
                    list.push("…".into());
                }
                let count = count_label(calls.len(), "call");
                lines.push(format!("{count}: {}", list.join(", ")));
            }
        }
        let failed = calls.iter().filter(|call| call.failed == Some(true));
        let percent = percentages(&self.sums[&id]);
        Tip {
            start: Some(id * self.step),
            end: Some((id + 1) * self.step),
            parts: (ALL.into_iter().zip(percent))
                .filter(|(_, percent)| *percent >= 2)
                .collect(),
            title: match self.threads[&id] {
                1 => "of quick steps".into(),
                _ => "of work side by side".into(),
            },
            lines,
            failures: failures(failed.map(|call| self.broken(call))),
            ..Tip::default()
        }
    }

    fn pause(&self, pause: &Pause, busy: bool) -> Tip {
        let state = self.subject.state;
        let label = state.map_or("", |state| &state.label);
        let title = match (pause.reason, pause.end) {
            (Reason::Prompt, _) => "Waited for a prompt".into(),
            (Reason::Answer, _) => "Waited for a reply".into(),
            (Reason::Yours, _) => "Awaiting prompt".into(),
            (Reason::Failed, _) => label.into(),
            (Reason::Other, _) if busy => "Waiting for subagents".into(),
            (Reason::Other, None) if state.is_some_and(|state| state.is_background()) => {
                format!("Waiting for {label}")
            }
            (Reason::Other, None) => "Waiting for subagents".into(),
            (Reason::Other, Some(_)) => "Idle".into(),
        };
        let lines = match title.as_str() {
            "Idle" => vec!["Went on without a prompt from you".into()],
            _ => Vec::new(),
        };
        Tip {
            start: pause.start,
            end: pause.end,
            title,
            lines,
            ..Tip::default()
        }
    }
}

fn times(text: &str, count: usize) -> String {
    match count {
        1 => text.into(),
        _ => format!("{text} × {count}"),
    }
}

/// The first two, with equal ones on one line.
fn failures(all: impl Iterator<Item = String>) -> Vec<String> {
    let mut counts = Vec::<(String, usize)>::new();
    for text in all {
        match counts.iter_mut().find(|(other, _)| *other == text) {
            Some((_, count)) => *count += 1,
            None => counts.push((text, 1)),
        }
    }
    let mut lines: Vec<_> = (counts.iter().take(2))
        .map(|(text, count)| times(text, *count))
        .collect();
    let rest: usize = counts.iter().skip(2).map(|(_, count)| count).sum();
    if rest > 0 {
        lines.push(format!("{rest} more failed"));
    }
    lines
}

/// Whole percentages that add up to 100.
pub(super) fn percentages<const N: usize>(parts: &[f64; N]) -> [u8; N] {
    let sum: f64 = parts.iter().sum();
    if sum <= 0. {
        return [0; N];
    }
    let exact = parts.map(|part| part / sum * 100.);
    let mut whole = exact.map(|part| part as u8);
    let missing = 100 - whole.iter().map(|part| usize::from(*part)).sum::<usize>();
    let mut order: Vec<_> = (0..N).collect();
    order.sort_by(|&a, &b| exact[b].fract().total_cmp(&exact[a].fract()));
    for i in order.into_iter().take(missing) {
        whole[i] += 1;
    }
    whole
}
