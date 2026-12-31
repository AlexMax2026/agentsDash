//! Estimate a full weekly allowance from matching activity and percentage changes.
//! A reset ends a measurement interval, while a plan change ends the sample.
use super::*;

const LOOKBACK: i64 = 3 * DAY;

#[derive(Serialize)]
pub(super) struct Trailing {
    pub(super) start: i64,
    needed: f64,
    used: f64,
    tokens: f64,
    usd: f64,
    size: Option<Size>,
}

pub(super) fn estimate(line: &Line, plan: &str, now: i64) -> Trailing {
    let sample = sample(&line.windows, plan, &line.spent, now, true);
    Trailing {
        start: now - LOOKBACK,
        needed: ENOUGH,
        used: sample.tenths / 10.,
        tokens: sample.total.tokens,
        usd: sample.total.usd,
        size: sample.size(),
    }
}

fn sample(windows: &[Window], plan: &str, spent: &Used, time: i64, with_range: bool) -> Sample {
    let start = time - LOOKBACK;
    let mut sample = Sample::default();
    // Without a tier, a reset cannot establish continuity with the preceding allowance.
    let windows = if plan.is_empty() {
        let Some(window) = windows.last().filter(|w| time < w.end) else {
            return sample;
        };
        std::slice::from_ref(window)
    } else {
        windows
    };
    for window in windows.iter().rev() {
        if window.plan != plan || window.end <= start {
            break;
        }
        if window.start < time {
            sample.include(
                window,
                spent,
                start.max(window.start),
                time.min(spent.complete),
                with_range,
            );
        }
    }
    sample
}

#[derive(Serialize)]
pub(super) struct TrendPoint {
    time: i64,
    used: f64,
    size: Option<TrendSize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrendSize {
    tokens: f64,
    usd: f64,
    token_change: Option<f64>,
    usd_change: Option<f64>,
}

fn change(current: f64, previous: f64) -> Option<f64> {
    (previous > 0.).then(|| (current / previous - 1.) * 100.)
}

/// Reconstruct each observation using only readings available at that time.
/// Include exact transitions, and keep the live endpoint identical to the sidebar.
pub(super) fn trend(
    line: &Line,
    start: i64,
    now: i64,
    live: Option<&Trailing>,
    can_estimate_unnamed: bool,
) -> Vec<TrendPoint> {
    let mut times = vec![start, now];
    let mut at = (start.div_euclid(HOUR) + 1) * HOUR;
    while at < now {
        times.push(at);
        at += if at < now - DAY { HOUR } else { 15 * MINUTE };
    }
    for window in line.windows.iter().rev().take_while(|w| w.end >= start) {
        if (start..now).contains(&window.start) {
            times.push(window.start);
        }
        // A change can fall between two ticks, especially when zoomed to 30 minutes.
        times.extend(
            window
                .readings
                .iter()
                .map(|r| r.time)
                .filter(|t| (start..now).contains(t)),
        );
    }
    times.sort_unstable();
    times.dedup();
    let mut points = Vec::with_capacity(times.len());
    for time in times {
        let end = line.windows.partition_point(|w| w.start <= time);
        let windows = &line.windows[..end];
        let Some(window) = windows.last() else {
            continue;
        };
        let plan = &window.plan;
        let (used, full) = if time == now {
            let used = live.map_or(0., |s| s.used);
            let full = live.and_then(|s| s.size).map(|s| Amount {
                tokens: s.tokens,
                usd: s.usd,
            });
            (used, full)
        } else if plan.is_empty() && !can_estimate_unnamed {
            (0., None)
        } else {
            let sample = sample(windows, plan, &line.spent, time, false);
            (sample.tenths / 10., sample.full())
        };
        let size = full.map(|current| {
            // Walk back from this observation's plan, so a return to an older
            // tier cannot compare across an intervening subscription.
            let old = sample(windows, plan, &line.spent, time - DAY, false).full();
            TrendSize {
                tokens: current.tokens,
                usd: current.usd,
                token_change: old.and_then(|v| change(current.tokens, v.tokens)),
                usd_change: old.and_then(|v| change(current.usd, v.usd)),
            }
        });
        points.push(TrendPoint { time, used, size });
    }
    points
}

/// Return the dated reference and the interval to check for missing usage.
pub(super) fn last_estimate(
    line: &Line,
    plan: &str,
    points: &[TrendPoint],
) -> Option<([i64; 2], Value)> {
    let (live, history) = points.split_last()?;
    // Enough usage without a size means there were no matching tokens.
    if live.size.is_some() || live.used >= ENOUGH {
        return None;
    }
    let (time, size) = history
        .iter()
        .rev()
        .find_map(|p| p.size.as_ref().map(|s| (p.time, s)))?;
    let end = line.windows.partition_point(|w| w.start <= time);
    let at = end.checked_sub(1)?;
    if line.windows[at..]
        .iter()
        .any(|w| w.plan != plan || w.ends_at_change)
    {
        return None;
    }
    // A named sample can span resets. An adjustment under the same name can
    // still be in its lookback even when the plotted timestamp is newer.
    let mut start = line.windows[at].start;
    if !plan.is_empty() {
        for window in line.windows[..at].iter().rev() {
            if window.plan != plan || window.end <= time - LOOKBACK {
                break;
            }
            if window.ends_at_change {
                return None;
            }
            start = window.start;
        }
    }
    let interval = [start.max(time - LOOKBACK), time];
    Some((
        interval,
        json!({"time":time,"tokens":size.tokens,"usd":size.usd}),
    ))
}

#[derive(Default)]
pub(super) struct Sample {
    total: Amount,
    tenths: f64,
    readings: usize,
    rates: Vec<Amount>,
}

impl Sample {
    pub(super) fn include(
        &mut self,
        window: &Window,
        spent: &Used,
        start: i64,
        complete: i64,
        with_range: bool,
    ) {
        let Some((readings, end)) = window.known(complete) else {
            return;
        };
        if end <= start {
            return;
        }
        let split = if start > window.start {
            readings.partition_point(|r| r.time <= start)
        } else {
            0
        };
        let (before, inside) = readings.split_at(split);
        let Some(last) = inside.last() else {
            return;
        };
        let skipped = if start == window.start {
            0.
        } else {
            // Clip both numerator and denominator at the same instant, including
            // an unchanged reading spanning the cutoff and gaps between readings.
            let (time, used) = before
                .last()
                .map_or((window.start, 0.), |r| (r.until, window.consumed(r)));
            let next = &inside[0];
            if time >= start {
                used
            } else {
                let part = spent.between(time, start);
                let whole = spent.between(time, next.time);
                used + (window.consumed(next) - used)
                    * share_of(part, whole, time, next.time, start)
            }
        };
        let delta = window.consumed(last) - skipped;
        if delta <= 0. {
            return;
        }
        self.total.add(spent.between(start, end));
        // Reported counters are tenths. Only the interval straddling the
        // cutoff can contribute a fraction of a tenth.
        self.tenths += (window.consumed(last) * 10.).round() - skipped * 10.;
        self.readings += inside.len();
        if !with_range {
            return;
        }
        let mut from = (start, window.baseline + skipped);
        for reading in inside {
            let points = reading.used - from.1;
            if points >= BLOCK {
                let part = spent.between(from.0, reading.time);
                self.rates.push(part.times(100. / points));
                from = (reading.time, reading.used);
            }
        }
    }

    fn full(&self) -> Option<Amount> {
        let used = self.tenths / 10.;
        (used >= ENOUGH && self.total.tokens > 0.).then(|| self.total.times(100. / used))
    }

    pub(super) fn size(self) -> Option<Size> {
        let full = self.full()?;
        let used = self.tenths / 10.;
        let mut rates = self.rates;
        // Tokens differ in price, so the range is one of prices, in the mix of the whole limit.
        let by = |amount: &Amount| {
            if full.usd > 0. {
                amount.usd
            } else {
                amount.tokens
            }
        };
        rates.sort_by(|a, b| by(a).total_cmp(&by(b)));
        // One reading that came late makes one part too small and the next one too large.
        if rates.len() >= 4 {
            rates = rates[1..rates.len() - 1].to_vec();
        }
        let range = match &rates[..] {
            [low, .., high] => Some([low, high].map(|v| [full.tokens * by(v) / by(&full), v.usd])),
            _ => None,
        };
        Some(Size {
            tokens: full.tokens,
            usd: full.usd,
            range,
            readings: self.readings,
            used,
        })
    }
}
