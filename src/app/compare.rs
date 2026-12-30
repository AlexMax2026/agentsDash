//! Compares what the pages show with what each client counted itself, once a day and after a
//! calibration.
use crate::{
    activity::{
        reports,
        totals::{self, Found},
    },
    infra::{now, paths::Paths, signal::Signal},
};
use anyhow::Result;
use serde::Serialize;
use std::time::Duration;

/// The first comparison can wait until the start of the app is over.
const SETTLE: Duration = Duration::from_secs(60);
const OFTEN: Duration = Duration::from_secs(10 * 60);
/// The first wait for a history that is behind the logs. Each further one is twice as long.
const SOON: Duration = Duration::from_secs(2);
const DAY: i64 = 24 * 60 * 60_000;

/// What the window and the menu bar have to know of the last comparison, on any of the computers.
#[derive(Clone, Copy, PartialEq, Serialize)]
pub(super) struct Comparison {
    time: i64,
    missing: i64,
}

impl Comparison {
    fn last(paths: &Paths) -> Result<Option<Self>> {
        let results = totals::last(paths)?;
        let time = results.values().map(|result| result.time).max();
        Ok(time.map(|time| Self {
            time,
            missing: results.values().map(|result| result.missing).sum(),
        }))
    }

    fn anywhere(own: Option<Self>, paths: &Paths) -> Result<Option<Self>> {
        let (time, missing) = reports::compared_elsewhere(paths)?;
        Ok(match own {
            None if time == 0 => None,
            None => Some(Self { time, missing }),
            Some(own) => Some(Self {
                time: own.time.max(time),
                missing: own.missing + missing,
            }),
        })
    }
}

/// Compare until told to stop. `begin` gets whether it is time, and tells whether to start: the
/// history must have everything that the logs have. `keep` stores what was found.
pub(super) fn watch(
    paths: &Paths,
    signal: &Signal,
    begin: impl Fn(bool) -> bool,
    show: impl Fn(Option<Comparison>),
    keep: impl Fn(Found) -> Result<()>,
) {
    let display = |own| {
        show(Comparison::anywhere(own, paths).unwrap_or_else(|error| {
            eprintln!("Could not read the comparisons of the other computers: {error}");
            own
        }));
    };
    let last = || {
        let last = Comparison::last(paths).unwrap_or_else(|error| {
            eprintln!("Could not read the last comparison: {error}");
            None
        });
        display(last);
        last
    };
    let mut known = last();
    // An update of the app can have closed a gap.
    let mut again = known.is_some_and(|known| known.missing > 0);
    signal.wait(SETTLE);
    let mut soon = SOON;
    while !signal.stopped() {
        let mut behind = false;
        let old = known.is_none_or(|known| now() - known.time >= DAY);
        if begin(old || again) {
            let found = totals::compare(paths, || signal.stopped());
            behind = matches!(found, Ok(None));
            let kept = found.and_then(|found| found.map(&keep).unwrap_or(Ok(())));
            if let Err(error) = kept {
                eprintln!("Could not compare the history with the clients: {error}");
            }
            again = behind;
            known = last();
        } else {
            display(known);
        }
        soon = if behind { (soon * 2).min(OFTEN) } else { SOON };
        signal.wait(if behind { soon / 2 } else { OFTEN });
    }
}
