//! What a session waits for, one thing at any moment. While the model answers, that is the server:
//! first nothing shows, then it writes a command, a reply or a change to a file. After that, this
//! Mac runs what the model asked for.
use super::{
    track::{Call, Reply, Track, What},
    work::Work,
};
use serde::{Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wait {
    /// Nothing shows yet: the request waits in line, the model reads the context and reasons.
    Think,
    /// Commands and replies.
    Write,
    /// Changes to files. Saving them takes no time.
    Edit,
    /// Commands, tests, reads and other tools on this Mac.
    Run,
    /// An answer in progress. The transcript tells its parts once it is complete.
    Answer,
}
/// The kinds that a complete answer and its calls divide into, and those with an answer in progress.
pub(super) const WAITS: usize = 4;
pub(super) const KINDS: usize = 5;
pub(super) const ALL: [Wait; KINDS] = [
    Wait::Think,
    Wait::Write,
    Wait::Edit,
    Wait::Run,
    Wait::Answer,
];

/// Hundreds of tips carry it, so it is a number.
impl Serialize for Wait {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(*self as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Piece {
    pub start: i64,
    /// None while the call still runs.
    pub end: Option<i64>,
    pub wait: Wait,
    /// The call that is written or runs.
    pub call: Option<usize>,
}

fn reply<'a>(reply: &'a Reply, calls: &'a [Call]) -> impl Iterator<Item = Piece> + 'a {
    let mut at = reply.start;
    let whole = (reply.start, reply.end, Wait::Answer, None);
    let whole = reply.whole.then_some(whole).into_iter();
    let parts = reply.parts.iter().filter(|_| !reply.whole);
    let pieces = parts.flat_map(move |part| {
        let (wait, call) = match part.what {
            What::Thinking => (Wait::Think, None),
            What::Text => (Wait::Write, None),
            What::Call(i) if calls[i].edits => (Wait::Edit, Some(i)),
            What::Call(i) => (Wait::Write, Some(i)),
        };
        let start = at;
        let end = part.end.max(start);
        let from = part.from.unwrap_or(start).clamp(start, end);
        at = end;
        [(start, from, Wait::Think, None), (from, end, wait, call)]
    });
    (whole.chain(pieces))
        .filter(|(start, end, ..)| end > start)
        .map(|(start, end, wait, call)| Piece {
            start,
            end: Some(end),
            wait,
            call,
        })
}

pub(super) fn thought(r: &Reply, calls: &[Call]) -> i64 {
    let thinking = reply(r, calls).filter(|p| p.wait == Wait::Think);
    thinking.map(|p| p.end.unwrap_or(p.start) - p.start).sum()
}

/// Everything one thread waited for, in time order and without overlap.
pub(super) fn pieces(track: &Track) -> Vec<Piece> {
    let (replies, calls) = (&track.replies, &track.calls);
    let mut all = Vec::<Piece>::new();
    for piece in replies.iter().flat_map(|r| reply(r, calls)) {
        match all.last_mut() {
            Some(last)
                if (last.end, last.wait, last.call)
                    == (Some(piece.start), piece.wait, piece.call) =>
            {
                last.end = piece.end;
            }
            _ => all.push(piece),
        }
    }
    // Subagents have pieces of their own, and a question waits for the user.
    let runs = |c: &&Call| !matches!(c.work, Work::Agents | Work::Ask);
    let runs = calls.iter().enumerate().filter(|(_, c)| runs(c));
    let mut runs: Vec<_> = runs
        .map(|(i, c)| (c.start, c.end.unwrap_or(i64::MAX), i))
        .collect();
    runs.sort_unstable();
    let mut next = 0;
    let mut done = i64::MIN;
    for (start, end, i) in runs {
        // The oldest call holds up the session. Later ones may only be queued behind it.
        let start = start.max(done);
        done = done.max(end);
        let mut add = |start: i64, end: i64| {
            if end > start {
                all.push(Piece {
                    start,
                    end: (end < i64::MAX).then_some(end),
                    wait: Wait::Run,
                    call: Some(i),
                });
            }
        };
        // The next step waits for an answer, even if a call still runs.
        while replies.get(next).is_some_and(|r| r.end <= start) {
            next += 1;
        }
        let mut at = start;
        for r in replies[next..].iter().take_while(|r| r.start < end) {
            add(at, r.start);
            at = at.max(r.end);
        }
        add(at, end);
    }
    all.sort_by_key(|p| p.start);
    all
}

/// Milliseconds by kind.
pub(super) type Time = [f64; KINDS];

/// Goes through a session and its subagents between two moments, and tells for every stretch how
/// much of it each kind gets. Threads that work at the same moment share it, so the parts add up to
/// the session's own time.
pub(super) fn sweep(
    pieces: impl Iterator<Item = (i64, i64, Wait)>,
    from: i64,
    to: i64,
    mut each: impl FnMut(i64, i64, Time),
) {
    let mut cuts = Vec::new();
    for (start, end, wait) in pieces {
        let (start, end) = (start.max(from), end.min(to));
        if end > start {
            cuts.push((start, 1, wait as usize));
            cuts.push((end, -1, wait as usize));
        }
    }
    cuts.sort_unstable();
    let mut on = [0; KINDS];
    let mut at = 0;
    for (moment, step, wait) in cuts {
        let threads: i64 = on.iter().sum();
        if threads > 0 && moment > at {
            each(at, moment, on.map(|n| n as f64 / threads as f64));
        }
        on[wait] += step;
        at = moment;
    }
}

/// Time by kind between two moments. Something that still runs is known up to the second one.
pub(super) fn split<'a>(
    pieces: impl Iterator<Item = &'a Piece>,
    from: i64,
    to: i64,
) -> [i64; WAITS] {
    let mut time = [0.; WAITS];
    let pieces = pieces.map(|p| (p.start, p.end.unwrap_or(to), p.wait));
    sweep(pieces, from, to, |start, end, share| {
        for (time, share) in time.iter_mut().zip(share) {
            *time += (end - start) as f64 * share;
        }
    });
    time.map(|ms| ms.round() as i64)
}
