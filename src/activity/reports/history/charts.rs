//! The charts of a range of days: a calendar of the days, and bars for local calendar weeks, by
//! themselves or as running totals. The Activity report and the series of the gateway fill them. The
//! answer holds every grouping and metric, so a choice on the page reads nothing.
use crate::activity::model::{Model, Series};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, HashMap},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::activity::reports) enum Metric {
    Bytes,
    Tokens,
    Minutes,
    Sessions,
    Models,
}
impl Metric {
    pub const ALL: [Self; 5] = [
        Self::Bytes,
        Self::Tokens,
        Self::Minutes,
        Self::Sessions,
        Self::Models,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Bytes => "bytes",
            Self::Tokens => "tokens",
            Self::Minutes => "minutes",
            Self::Sessions => "sessions",
            Self::Models => "models",
        }
    }
}

/// What was measured, in the order of `Metric`. None without a measurement.
pub(in crate::activity::reports) type Amounts = [Option<i64>; 5];

/// The apps and models of an interval, and the bytes that count for each model of a group.
#[derive(Default)]
pub(in crate::activity::reports) struct Slice {
    pub total: Amounts,
    pub apps: Vec<(String, Amounts)>,
    pub models: Vec<(String, Amounts)>,
    pub shared: Vec<(Vec<String>, i64)>,
}

#[derive(Default)]
pub(in crate::activity::reports) struct Range {
    pub days: Vec<Slice>,
    pub active: Vec<bool>,
    /// Indices into the day edges, including both ends of the range.
    pub week_boundaries: Vec<usize>,
    pub weeks: Vec<Slice>,
    /// The totals reached by the end of each day.
    pub running: Vec<Amounts>,
    /// What every app and model had reached by the end of each week. The last one is of the range.
    pub reached: Vec<Slice>,
}

/// `edges` are those of the days.
pub(in crate::activity::reports) fn charts(
    range: &Range,
    edges: &[i64],
    metrics: &[Metric],
) -> Value {
    let weeks: Vec<i64> = range.week_boundaries.iter().map(|&i| edges[i]).collect();
    let mut run = 0;
    let streak = range.active.iter().map(|&active| {
        run = if active { run + 1 } else { 0 };
        run
    });
    let grouped = |by_app: bool| -> Map<String, Value> {
        let chart = |&metric: &Metric| {
            let value = json!({
                "days": calendar(&range.days, by_app, metric),
                "weekly": bars(range, edges, by_app, metric, false),
                "cumulative": bars(range, edges, by_app, metric, true),
            });
            (metric.key().to_owned(), value)
        };
        metrics.iter().map(chart).collect()
    };
    json!({"weeks": weeks, "active": range.active.iter().filter(|&&active| active).count(),
        "streak": streak.max().unwrap_or(0), "apps": grouped(true), "models": grouped(false)})
}

/// The charts of the gateway's series: the bytes of each day by app and model, which add up over
/// days.
pub fn wire(edges: &[i64], series: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Wire {
        values: Vec<i64>,
        counts: Vec<i64>,
        apps: Vec<BTreeMap<String, i64>>,
        models: Vec<BTreeMap<String, i64>>,
    }
    let wire = Wire::deserialize(series)?;
    let days = edges.len().saturating_sub(1);
    let lengths = [
        wire.values.len(),
        wire.counts.len(),
        wire.apps.len(),
        wire.models.len(),
    ];
    ensure!(
        days > 0 && lengths == [days; 4],
        "Incomplete series of the gateway"
    );
    let bytes = |value: i64| {
        let mut amounts = Amounts::default();
        amounts[Metric::Bytes as usize] = Some(value);
        amounts
    };
    let slice = |total: i64, apps: &BTreeMap<String, i64>, models: &BTreeMap<String, i64>| {
        let rows = |rows: &BTreeMap<String, i64>| {
            let row = |(name, &value): (&String, &i64)| (name.clone(), bytes(value));
            rows.iter().map(row).collect()
        };
        Slice {
            total: bytes(total),
            apps: rows(apps),
            models: rows(models),
            shared: Vec::new(),
        }
    };
    let mut range = Range {
        week_boundaries: super::week_boundaries(edges)?,
        ..Range::default()
    };
    let (mut total, mut apps, mut models) = (0, BTreeMap::new(), BTreeMap::new());
    let mut week = (0, BTreeMap::new(), BTreeMap::new());
    let add = |sum: &mut BTreeMap<String, i64>, day: &BTreeMap<String, i64>| {
        for (name, value) in day {
            *sum.entry(name.clone()).or_default() += value;
        }
    };
    for day in 0..days {
        let value = wire.values[day];
        range
            .days
            .push(slice(value, &wire.apps[day], &wire.models[day]));
        range.active.push(wire.counts[day] > 0);
        total += value;
        week.0 += value;
        for (sum, rows) in [
            (&mut apps, &wire.apps),
            (&mut week.1, &wire.apps),
            (&mut models, &wire.models),
            (&mut week.2, &wire.models),
        ] {
            add(sum, &rows[day]);
        }
        range.running.push(bytes(total));
        if day + 1 == range.week_boundaries[range.weeks.len() + 1] {
            let (value, apps_of_week, models_of_week) = std::mem::take(&mut week);
            range
                .weeks
                .push(slice(value, &apps_of_week, &models_of_week));
            range.reached.push(slice(total, &apps, &models));
        }
    }
    Ok(charts(&range, edges, &[Metric::Bytes]))
}

/// Square root steps keep quiet days apart, and even steps make the busiest cells stand out.
#[derive(Clone, Copy)]
pub(in crate::activity::reports) enum Steps {
    SquareRoot,
    Even,
}

pub(in crate::activity::reports) struct HeatScale {
    ceiling: f64,
    power: f64,
}
impl HeatScale {
    /// A few very large imports should not collapse quieter days into one shade.
    pub fn new(values: &[i64], steps: Steps) -> Self {
        let mut ranked: Vec<i64> = values.iter().copied().filter(|&value| value > 0).collect();
        ranked.sort_unstable();
        let place = (ranked.len().saturating_sub(1) as f64 * 0.95) as usize;
        Self {
            ceiling: ranked.get(place).map_or(0., |&value| value as f64),
            power: match steps {
                Steps::SquareRoot => 0.5,
                Steps::Even => 1.,
            },
        }
    }

    pub fn level(&self, value: i64) -> u8 {
        if value <= 0 {
            return 0;
        }
        let share = value as f64 / self.ceiling.max(1.);
        (1 + (share.powf(self.power) * 5.99) as i64).min(6) as u8
    }

    /// Two significant digits, rounded up so every total above it has the last shade.
    pub fn top(&self) -> i64 {
        let bound = (5. / 5.99f64).powf(1. / self.power) * self.ceiling.max(1.);
        let unit = 10f64.powf((bound.log10().floor() - 1.).max(0.));
        ((bound / unit).ceil() * unit) as i64
    }
}

/// How many days one color leads, with the models or apps behind it.
struct Tally {
    series: Series,
    days: i64,
    /// Days by the place of a name.
    versions: BTreeMap<usize, i64>,
}

/// A name that leads a day: how it is ordered among the leaders, and the color that it counts for.
struct Leader<'a> {
    name: &'a str,
    member: Series,
    group: Series,
}
impl<'a> Leader<'a> {
    fn new(name: &'a str, by_app: bool) -> Self {
        let (member, group) = if by_app {
            (Series::app(name), Series::app(name))
        } else {
            let member = Series {
                name: name.to_owned(),
                tone: Model::of(name).tone,
                family: None,
            };
            (member, Series::tier(name))
        };
        Self {
            name,
            member,
            group,
        }
    }
}

/// The leaders of each day, its shade by the total, and the days that each color leads.
pub(in crate::activity::reports) fn calendar(
    days: &[Slice],
    by_app: bool,
    metric: Metric,
) -> Value {
    let values: Vec<i64> = days
        .iter()
        .map(|day| day.total[metric as usize].unwrap_or(0))
        .collect();
    let scale = HeatScale::new(&values, Steps::SquareRoot);
    // A distinct-model count has one unit per known ID. Versions share a hue, not an identity.
    let distinct = metric == Metric::Models && !by_app;
    let mut names = Vec::<Leader>::new();
    let mut places = HashMap::<&str, usize>::new();
    let (mut leaders, mut amounts) = (Vec::new(), Vec::new());
    let mut tallies = Vec::<Tally>::new();
    for day in days {
        let rows = if by_app { &day.apps } else { &day.models };
        let value = |amounts: &Amounts| amounts[metric as usize].unwrap_or(0);
        let high = rows.iter().map(|(_, amounts)| value(amounts)).max();
        let high = high.filter(|&high| !distinct && high > 0);
        let led = rows.iter().filter(|(name, amounts)| match distinct {
            true => !name.is_empty(),
            false => Some(value(amounts)) == high,
        });
        let mut members: Vec<usize> = led
            .map(|(name, _)| {
                *places.entry(name).or_insert_with(|| {
                    names.push(Leader::new(name, by_app));
                    names.len() - 1
                })
            })
            .collect();
        members.sort_by(|&a, &b| names[a].member.cmp(&names[b].member));
        // Two leaders from one tier count once for it.
        let mut counted = Vec::new();
        for &member in &members {
            let group = &names[member].group;
            let place = tallies.iter().position(|tally| tally.series == *group);
            let place = place.unwrap_or_else(|| {
                tallies.push(Tally {
                    series: group.clone(),
                    days: 0,
                    versions: BTreeMap::new(),
                });
                tallies.len() - 1
            });
            *tallies[place].versions.entry(member).or_default() += 1;
            if !counted.contains(&place) {
                counted.push(place);
                tallies[place].days += 1;
            }
        }
        leaders.push(members);
        amounts.push(high);
    }
    json!({"levels": values.iter().map(|&value| scale.level(value)).collect::<Vec<_>>(),
        "top": scale.top(), "names": names.iter().map(|leader| leader.name).collect::<Vec<_>>(),
        "leaders": leaders, "amounts": amounts, "series": ranked(tallies, &names)})
}

/// Makers and their tiers run from most days to fewest.
fn ranked(mut tallies: Vec<Tally>, names: &[Leader]) -> Vec<Value> {
    let maker = |series: &Series| series.family.map_or("", |family| family.name());
    let mut makers = HashMap::new();
    for tally in &tallies {
        *makers.entry(maker(&tally.series)).or_insert(0) += tally.days;
    }
    tallies.sort_by(|a, b| {
        let (x, y) = (&a.series, &b.series);
        if x.family != y.family {
            let (first, second) = (maker(x), maker(y));
            makers[second]
                .cmp(&makers[first])
                .then_with(|| first.cmp(second))
        } else {
            b.days.cmp(&a.days).then_with(|| x.cmp(y))
        }
    });
    let row = |tally: Tally| {
        let mut versions: Vec<(usize, i64)> = tally.versions.into_iter().collect();
        versions.sort_by(|a, b| match b.1.cmp(&a.1) {
            Ordering::Equal => names[a.0].name.cmp(names[b.0].name),
            order => order,
        });
        let mut row = json!(tally.series);
        row["days"] = json!(tally.days);
        row["versions"] = json!(versions);
        row
    };
    tallies.into_iter().map(row).collect()
}

/// What each color of one bar adds up to, and those with a message that several models count.
#[derive(Default)]
struct Folded {
    sums: BTreeMap<Series, i64>,
    joined: BTreeSet<Series>,
}

/// The colors of bars: an app, or the maker of a model.
struct Colors<'a> {
    by_app: bool,
    known: HashMap<&'a str, Series>,
}
impl<'a> Colors<'a> {
    fn of(&mut self, name: &'a str) -> Series {
        let by_app = self.by_app;
        let new = || match by_app {
            true => Series::app(name),
            false => Series::maker(name),
        };
        self.known.entry(name).or_insert_with(new).clone()
    }

    fn fold(&mut self, slice: &'a Slice, metric: Metric) -> Folded {
        let mut folded = Folded::default();
        let rows = if self.by_app {
            &slice.apps
        } else {
            &slice.models
        };
        for (name, amounts) in rows {
            let value = amounts[metric as usize].unwrap_or(0);
            if value > 0 {
                *folded.sums.entry(self.of(name)).or_default() += value;
            }
        }
        // Only logged bytes of models can count twice. An app's own amounts are exact.
        if metric != Metric::Bytes || self.by_app {
            return folded;
        }
        for (models, bytes) in slice.shared.iter().filter(|(_, bytes)| *bytes > 0) {
            let mut times = BTreeMap::<Series, i64>::new();
            for name in models {
                *times.entry(self.of(name)).or_default() += 1;
            }
            for (color, times) in times {
                if let Some(sum) = folded.sums.get_mut(&color) {
                    *sum -= (times - 1) * bytes;
                }
                folded.joined.insert(color);
            }
        }
        folded
    }
}

pub(in crate::activity::reports) fn bars(
    range: &Range,
    edges: &[i64],
    by_app: bool,
    metric: Metric,
    cumulative: bool,
) -> Value {
    let mut colors = Colors {
        by_app,
        known: HashMap::new(),
    };
    let empty = Slice::default();
    let whole = colors.fold(range.reached.last().unwrap_or(&empty), metric);
    let slices = if cumulative {
        &range.reached
    } else {
        &range.weeks
    };
    let folded: Vec<Folded> = slices
        .iter()
        .map(|slice| colors.fold(slice, metric))
        .collect();
    let mut members = BTreeMap::<&Series, BTreeSet<&str>>::new();
    for (name, color) in &colors.known {
        members.entry(color).or_default().insert(name);
    }
    let running: Vec<i64> = range
        .running
        .iter()
        .map(|amounts| amounts[metric as usize].unwrap_or(0))
        .collect();
    let totals: Vec<i64> = (slices.iter().enumerate())
        .map(|(bar, slice)| match cumulative {
            true => running[range.week_boundaries[bar + 1] - 1],
            false => slice.total[metric as usize].unwrap_or(0),
        })
        .collect();
    let series: Vec<Value> = (whole.sums.iter())
        .map(|(color, total)| {
            let parts = folded.iter().map(|bar| bar.sums.get(color).copied());
            let mut row = json!(color);
            row["members"] = json!(members[color]);
            row["total"] = json!(total);
            row["joined"] = json!(whole.joined.contains(color));
            row["parts"] = json!(parts.map(Option::unwrap_or_default).collect::<Vec<_>>());
            row
        })
        .collect();
    let joined: Vec<Vec<usize>> = (folded.iter())
        .map(|bar| {
            let places = whole.sums.keys().enumerate();
            let joined = places.filter(|(_, color)| bar.joined.contains(color));
            joined.map(|(place, _)| place).collect()
        })
        .collect();
    // Groups can share a session or a minute. An app's own count is exact, but adding a maker's
    // models would count some twice, so those show proportions only.
    let reading = match metric {
        Metric::Bytes | Metric::Tokens => "both",
        Metric::Models => "amount",
        _ if by_app => "amount",
        _ => "share",
    };
    let marks = match cumulative {
        true => milestones(&running, edges, &range.week_boundaries[1..], metric),
        false => Vec::new(),
    };
    json!({"reading": reading, "totals": totals, "series": series, "joined": joined,
        "milestones": marks})
}

/// The smallest round step that leaves at most five lines. Long active times count in whole hours.
fn step(peak: i64, metric: Metric) -> i64 {
    let peak = peak as f64;
    let unit = if metric == Metric::Minutes && peak >= 180. {
        60.
    } else {
        1.
    };
    if peak < 1. {
        return 1;
    }
    let scale = 10f64.powf((peak / unit).log10().floor());
    let steps = [10., 5., 4., 2., 1., 0.5].map(|parts| scale / parts);
    let fits = |&step: &f64| step >= 1. && step == step.round() && peak / unit / step < 6.;
    (steps.into_iter().find(fits).unwrap_or(scale) * unit) as i64
}

/// The first day on which the running total reached each round step.
fn milestones(running: &[i64], edges: &[i64], week_ends: &[usize], metric: Metric) -> Vec<Value> {
    let step = step(running.last().copied().unwrap_or(0), metric);
    let mut marks = Vec::new();
    let mut last = 0;
    for (day, &total) in running.iter().enumerate() {
        while (marks.len() as i64 + 1) * step <= total {
            let value = (marks.len() as i64 + 1) * step;
            let bar = week_ends.partition_point(|&end| end <= day);
            marks.push(json!({"value": value, "time": edges[day], "bar": bar,
                "days": day - last}));
            last = day;
        }
    }
    marks
}
