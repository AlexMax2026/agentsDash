//! Where the time on the axis went, added up over all sessions, and what holds them up most.
use super::{
    bars::{Axis, Family, columns, thousandths},
    state::{Group, QUIET, Usual},
    tips::percentages,
    waits::{KINDS, Time, WAITS, Wait, thought},
    work::Work,
};
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};

/// A wait for the user shorter than this is none.
const MOMENT: i64 = 1000;

#[derive(Serialize)]
pub(super) struct Sums {
    /// How long one column of the chart is.
    step: i64,
    columns: Vec<Column>,
    /// Milliseconds by kind.
    spent: [i64; KINDS],
    /// How many sessions worked.
    sessions: usize,
    /// The share of each kind over the past week.
    usual: Option<[f64; WAITS]>,
    waits: Waits,
    thought: Option<Thought>,
    writing: Option<Writing>,
    /// Changes to files.
    changes: usize,
    /// What ran longest on this Mac.
    programs: Vec<(String, i64)>,
    verdict: Verdict,
}

/// How many sessions waited for each kind in one column of the clock, on average, in thousandths.
struct Column(i64, [u16; KINDS]);
impl Serialize for Column {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let [think, write, edit, run, answer] = self.1;
        (self.0, think, write, edit, run, answer).serialize(s)
    }
}

#[derive(Debug, Default, PartialEq, Serialize)]
struct Waits {
    count: usize,
    total: i64,
    longest: i64,
}

/// How long nothing showed in half of the answers.
#[derive(Debug, PartialEq, Serialize)]
struct Thought {
    now: i64,
    /// How many times the usual, where that is worth a word.
    above: Option<f64>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Writing {
    Commands,
    Replies,
    Both,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    /// No session has a turn open.
    Nobody {},
    /// So many sessions wait for the user, the longest since then.
    You { sessions: usize, since: i64 },
    /// No answer is complete yet.
    Answer {},
    /// The kind that took most of the time, or two that took about as much, with their percent. The
    /// usual percent only stands next to a single one.
    Kinds {
        kinds: Vec<(Wait, u8)>,
        usual: Option<u8>,
    },
}

fn median(mut values: Vec<i64>) -> Option<i64> {
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

pub(super) fn sums(
    sessions: &[Family],
    names: &[String],
    usual: Option<&Usual>,
    step: i64,
    axis: &Axis,
    stale: bool,
) -> Sums {
    let Axis { start, seen, .. } = *axis;
    let mut all = BTreeMap::<i64, Time>::new();
    let mut spent = Time::default();
    let mut working = 0;
    let (mut thoughts, mut usual_thoughts) = (Vec::new(), Vec::new());
    let (mut written, mut called) = (0, 0);
    let mut changes = 0;
    let mut programs = HashMap::<&str, i64>::new();
    for session in sessions {
        let own = columns(&session.strands, step, start, seen);
        working += !own.is_empty() as usize;
        for (id, time) in own {
            let column = all.entry(id).or_default();
            for (kind, ms) in time.into_iter().enumerate() {
                column[kind] += ms;
                spent[kind] += ms;
            }
        }
        for strand in &session.strands {
            let track = strand.track;
            for reply in track
                .replies
                .iter()
                .filter(|r| start < r.end && r.end <= seen)
            {
                thoughts.push(thought(reply, &track.calls));
                let model = &names[reply.model];
                usual_thoughts.extend(usual.and_then(|v| v.thinking(session.app, model)));
            }
            for bit in strand.bits.iter().filter(|bit| bit.end > start) {
                let time = bit.end - bit.start.max(start);
                let call = bit.call.map(|i| &track.calls[i]);
                match bit.wait {
                    Wait::Think | Wait::Answer => (),
                    Wait::Write => {
                        written += time;
                        called += if call.is_some() { time } else { 0 };
                    }
                    Wait::Edit => changes += 1,
                    Wait::Run => {
                        let program = call.and_then(|call| call.program);
                        let name = match program {
                            Some(name) => &names[name],
                            None if call.is_some_and(|call| call.work == Work::Read) => "reads",
                            None => "tools",
                        };
                        *programs.entry(name).or_default() += time;
                    }
                }
            }
        }
    }
    // The first and the last column are only partly on the axis.
    let average = |(id, time): (i64, Time)| {
        let length = seen.min((id + 1) * step) - start.max(id * step);
        Column(id * step, time.map(|ms| thousandths(ms, length)))
    };
    let mut programs: Vec<_> = programs.into_iter().collect();
    programs.sort_by(|a, b| (b.1, a.0).cmp(&(a.1, b.0)));
    programs.truncate(2);
    let shares = usual.and_then(|usual| usual.waits);
    Sums {
        step,
        columns: all.into_iter().map(average).collect(),
        spent: spent.map(|ms| ms as i64),
        sessions: working,
        usual: shares,
        waits: waits(sessions, axis),
        thought: median(thoughts).map(|now| Thought {
            now,
            above: median(usual_thoughts)
                .filter(|usual| *usual > 0 && now * 2 >= usual * 3)
                .map(|usual| now as f64 / usual as f64),
        }),
        writing: (written > 0).then(|| match called as f64 / written as f64 {
            share if share > 0.7 => Writing::Commands,
            share if share < 0.3 => Writing::Replies,
            _ => Writing::Both,
        }),
        changes,
        programs: (programs.into_iter())
            .map(|(name, time)| (name.into(), time))
            .collect(),
        verdict: verdict(sessions, &spent, shares, stale),
    }
}

/// Approvals, questions, and finished turns until the next prompt. Without one, the session is quiet
/// after a while, and nobody waits any more.
fn waits(sessions: &[Family], axis: &Axis) -> Waits {
    let mut waits = Waits::default();
    let mut add = |start: i64, end: i64| {
        let length = end.min(start + QUIET).min(axis.seen) - start.max(axis.start);
        if length >= MOMENT {
            waits.count += 1;
            waits.total += length;
            waits.longest = waits.longest.max(length);
        }
    };
    for session in sessions {
        for ((turn, next), prompted) in (session.turns.iter())
            .zip(session.turns.iter().skip(1))
            .zip(session.prompted.iter().skip(1))
        {
            if let Some(end) = turn.end.filter(|_| *prompted) {
                add(end, next.start);
            }
        }
        let calls = session.strands.iter().take(1).flat_map(|s| &s.track.calls);
        for call in calls.filter(|call| call.work == Work::Ask) {
            if let Some(end) = call.end {
                add(call.start, end);
            }
        }
        if session.state.waits_for_user() {
            add(session.state.since, axis.seen);
        }
    }
    waits
}

fn verdict(sessions: &[Family], spent: &Time, usual: Option<[f64; WAITS]>, stale: bool) -> Verdict {
    let works = |s: &Family| match s.state.group {
        Group::Needs => s.state.is_stalled(),
        group => group == Group::Working && !s.state.is_over(),
    };
    if !stale && !sessions.iter().any(works) {
        let waiting = sessions.iter().filter(|s| s.state.waits_for_user());
        let since: Vec<_> = waiting.map(|s| s.state.since).collect();
        return match since.iter().min() {
            Some(&longest) => Verdict::You {
                sessions: since.len(),
                since: longest,
            },
            None => Verdict::Nobody {},
        };
    }
    let known: [f64; WAITS] = std::array::from_fn(|kind| spent[kind]);
    let sum: f64 = known.iter().sum();
    if sum <= 0. {
        return Verdict::Answer {};
    }
    let percent = percentages(&known);
    let mut order = [Wait::Think, Wait::Write, Wait::Edit, Wait::Run];
    order.sort_by(|a, b| known[*b as usize].total_cmp(&known[*a as usize]));
    let [first, second, ..] = order;
    let close = (known[first as usize] - known[second as usize]) / sum < 0.05;
    let kinds = order.iter().take(if close { 2 } else { 1 });
    Verdict::Kinds {
        kinds: kinds.map(|kind| (*kind, percent[*kind as usize])).collect(),
        usual: usual
            .filter(|_| !close)
            .map(|usual| percentages(&usual)[first as usize]),
    }
}
