//! The Usage page over the complete books of all computers.
//!
//! ```text
//! history -> Books, one for each computer -> Inputs -> agents, groups --+
//!        `-> Spent by computer, at the time of each response -----------+-> lines -> report
//! ```
//!
//! The limits and the tokens come from one snapshot, so no percentage stands beside sums of another
//! moment.
use super::{super::book::Rows, *};
use crate::{
    activity::reports::{
        coverage::{self, Coverage, Question, Resident, Until},
        words,
    },
    app::{
        host,
        limits::{awake, book::TABLES, united},
    },
    history::{
        Folder, Snapshot, derive, facts::clocks::Clock, read::observations, store::read::Reach,
    },
};
use anyhow::Context;
use rusqlite::Connection;

type PerClient<T> = [T; CLIENTS.len()];

struct Source<'a> {
    uid: [u8; 16],
    /// Until when its use is known. No end for this one.
    through: PerClient<i64>,
    /// When the last exchange with it was complete. No end for this one.
    received: PerClient<i64>,
    rows: Rows<'a>,
}
struct Known {
    uid: [u8; 16],
    through: PerClient<i64>,
    received: PerClient<i64>,
    owners: Vec<(App, Owners)>,
    /// It was removed, so nobody uses an account there any more.
    ended: bool,
}

struct Inputs {
    /// By place, so this one is first.
    computers: Vec<Known>,
    agents: Vec<Agent>,
    groups: BTreeMap<(usize, String, i64), Vec<Reading>>,
    families: Vec<Family>,
    names: Vec<(App, String)>,
    first: Option<i64>,
}

/// The account of an anonymous log reading is resolved before this step.
fn returns(readings: &mut Vec<(usize, Reading)>) {
    readings.sort_by_key(|(_, r)| (r.time, r.used == 0.));
    let mut active = Vec::new();
    readings.retain_mut(|(_, r)| {
        if r.used > 0. {
            active.push(r.resets);
            return true;
        }
        if r.resets != 0 {
            return true;
        }
        while active
            .last()
            .is_some_and(|end| *end <= r.time.saturating_add(60_000))
        {
            active.pop();
        }
        if let Some(&reset) = active.last() {
            r.resets = reset;
            true
        } else {
            false
        }
    });
}

/// The books that count, this computer first and then by identifier. All lists have this order.
struct Books {
    books: Vec<Book>,
    computers: Vec<Arc<str>>,
    uids: Vec<[u8; 16]>,
    coverage: Coverage,
    /// What corrects the times of a book for the order of all readings.
    clocks: Vec<Clock>,
}
impl Books {
    fn known(&self, place: usize) -> &coverage::Known {
        (self.coverage.find(self.uids[place])).expect("every counted book has a statement")
    }

    /// Until when the use of a client is known on a computer. No end for this one while it collects,
    /// and 0 before the first statement.
    fn through(&self, place: usize, app: App, now: i64) -> i64 {
        let known = self.known(place);
        let adjusted = |at| self.clocks[place].adjusted(at).min(now);
        match (known.end, known.told(app)) {
            (Some(end), _) if end > 0 => adjusted(end),
            (_, Until::Open) => i64::MAX,
            (_, Until::Unknown) => 0,
            (_, told @ Until::Time(_)) if known.here && !told.behind(now) => i64::MAX,
            (_, Until::Time(at)) => adjusted(at),
        }
    }

    /// Which computer told a limit, this one before others that told the same.
    fn teller(&self, agent: &Agent, models: &str, limit: &Limit) -> Result<usize> {
        for (place, book) in self.books.iter().enumerate() {
            let answers = book.rows().clients(agent.app)?.into_iter();
            let answered = answers
                .filter(|answer| answer.key == agent.account)
                .flat_map(|answer| answer.groups)
                .filter(|group| group.models == models)
                .flat_map(|group| group.limits)
                .any(|told| told == *limit);
            if answered || book.rows().tells(agent.app, models, limit)? {
                return Ok(place);
            }
        }
        Ok(0)
    }

    /// When a computer was heard last. Never for one that was removed, so that nobody waits for it.
    fn received(&self, place: usize, app: App, now: i64) -> i64 {
        let known = self.known(place);
        match known.end {
            Some(_) => 0,
            None if known.here => i64::MAX,
            None => known.heard.unwrap_or(0).max(self.through(place, app, now)),
        }
    }
}
/// `since` leaves out readings of earlier months, which no limit of now needs.
fn histories(
    paths: &Paths,
    resident: Option<&Resident>,
    now: i64,
    since: i64,
) -> Result<Option<(Snapshot, Books)>> {
    let folder = Folder::new(&paths.state)?;
    let Some(source) = folder.snapshot()? else {
        return Ok(None);
    };
    let peers = folder
        .local_snapshot()?
        .map(|db| db.peers())
        .transpose()?
        .unwrap_or_default();
    let coverage = Coverage::read(&source, &peers, resident, now)?;
    let counted = derive::books::counted(&source.db)?;
    let own = counted.first().context("Missing local book")?.uid;
    let direct = |uid| peers.iter().any(|p| p.book == uid);
    let mut found = Books {
        books: vec![],
        computers: vec![],
        uids: vec![],
        clocks: vec![],
        coverage,
    };
    for book in &counted {
        let uid = book.uid;
        // The smaller identifier has the common time.
        let origin = if book.id != 1 {
            (own < uid && direct(uid)).then_some(own)
        } else {
            let smaller = counted.iter().map(|book| book.uid);
            smaller.filter(|other| *other < own && direct(*other)).min()
        };
        let clock = match origin {
            Some(origin) => Clock::load(&source.db, origin, uid)?,
            None => Clock::default(),
        };
        found.books.push(Book {
            db: observations::for_book(&source, book.id, TABLES, Some(since), &clock)?,
        });
        let id = format!("{:032x}", u128::from_be_bytes(uid));
        found.computers.push(id.into());
        found.uids.push(uid);
        found.clocks.push(clock);
    }
    Ok(Some((source, found)))
}

impl Books {
    fn inputs(&self, now: i64) -> Result<Inputs> {
        let sources = (self.books.iter().enumerate()).map(|(place, book)| Source {
            uid: self.uids[place],
            through: CLIENTS.map(|(app, _)| self.through(place, app, now)),
            received: CLIENTS.map(|(app, _)| self.received(place, app, now)),
            rows: book.rows(),
        });
        let mut inputs = Inputs::load(&sources.collect::<Vec<_>>())?;
        for (place, computer) in inputs.computers.iter_mut().enumerate() {
            computer.ended = self.known(place).end.is_some();
        }
        Ok(inputs)
    }
}

/// The limits of every account now, for Overview.
#[derive(Default)]
pub(in crate::app::limits) struct Latest {
    /// The identifiers of the computers by place, this one first.
    pub computers: Vec<String>,
    pub accounts: Vec<Account>,
}
pub(in crate::app::limits) struct Account {
    pub app: App,
    pub key: String,
    pub here: bool,
    pub signed: bool,
    /// Another computer that used it last.
    pub elsewhere: Option<usize>,
    pub issue: Option<String>,
    /// Empty when no client names it.
    pub plan: String,
    /// The models, the limit and the place of the computer that told it. The main one is first.
    pub limits: Vec<(String, Limit, usize)>,
}

/// The same percentages as on the Usage page. They need no tokens: what was used beside a limit only
/// moves the start of its window.
pub(in crate::app::limits) fn latest(paths: &Paths, now: i64) -> Result<Latest> {
    let Some((_, data)) = histories(paths, None, now, now - 2 * WEEK * MINUTE)? else {
        return Ok(Latest::default());
    };
    let mut inputs = data.inputs(now)?;
    let nothing = || {
        (0..inputs.families.len())
            .map(|_| Spent::default())
            .collect()
    };
    let nothing: Vec<Vec<_>> = data.uids.iter().map(|_| nothing()).collect();
    let lines = inputs.lines(&nothing, now);
    let mut accounts = Vec::new();
    for (at, agent) in inputs.agents.iter().enumerate() {
        let own = || lines.iter().filter(move |line| line.agent == at);
        let (plan, balances) = balances(&agent.client, own, now);
        let last = |known: &Known| !known.ended && known.owners(agent.app).last() == agent.account;
        let mut others = (inputs.computers.iter().enumerate()).skip(1);
        let mut limits = Vec::new();
        for row in balances {
            let place = data.teller(agent, row.models, &row.limit)?;
            limits.push((row.models.to_owned(), row.limit, place));
        }
        accounts.push(Account {
            app: agent.app,
            key: agent.account.clone(),
            here: agent.here,
            signed: agent.signed,
            elsewhere: others
                .find(|(_, known)| last(known))
                .map(|(place, _)| place),
            // Its logs have the limits of Codex as well.
            issue: (agent.client.issue.clone()).filter(|_| agent.app != App::Codex),
            plan: plan.to_owned(),
            limits,
        });
    }
    Ok(Latest {
        computers: data.computers.iter().map(ToString::to_string).collect(),
        accounts,
    })
}

pub(in crate::app::limits) fn page(paths: &Paths, scope: &PageScope, now: i64) -> Result<Value> {
    let Some((source, data)) = histories(paths, host::resident(paths).as_ref(), now, 0)? else {
        return Ok(report(&[], &[], &[], now));
    };
    let mut inputs = data.inputs(now)?;
    let snapshot = source.combined_for(None)?;
    let start = inputs.first.unwrap_or(now).min(now - SPAN);
    let used = Spent::books(
        &snapshot,
        &data.uids,
        |place, app| data.through(place, app, now).min(now),
        [start, now],
        &scope.prices,
        &inputs.families,
    )?;
    let mut lines = inputs.lines(&used, now);
    inputs.explain(&mut lines, &data, snapshot.records(), now)?;
    let several = data.computers.len() > 1;
    let computers = if several { &data.computers[..] } else { &[] };
    let mut result = report(&inputs.agents, &lines, computers, now);
    Reach::new(paths, "")?.describe(&mut result);
    // Both computers show the same order.
    let order: Vec<_> = (result["computers"].as_array().into_iter().flatten())
        .map(|row| row["id"].clone())
        .collect();
    let place = |row: &Value| order.iter().position(|id| *id == row["computer"]);
    for agent in result["agents"].as_array_mut().into_iter().flatten() {
        for limit in agent["limits"].as_array_mut().into_iter().flatten() {
            if let Some(split) = limit.get_mut("split").and_then(Value::as_array_mut) {
                split.sort_by_key(place);
            }
        }
    }
    let names = data.uids.iter().filter_map(|uid| data.coverage.find(*uid));
    let names: Vec<_> = names.map(|known| known.name.as_str()).collect();
    result["noMatch"] = json!(words::unmatched(&names));
    let question = Question::default();
    data.coverage
        .describe(snapshot.records(), &question, &mut result)?;
    Ok(result)
}

impl Inputs {
    fn load(sources: &[Source]) -> Result<Self> {
        let mut computers = vec![];
        for source in sources {
            let mut owners = vec![];
            for (app, _) in CLIENTS {
                owners.push((app, Owners::new(source.rows.signed(app)?)));
            }
            computers.push(Known {
                uid: source.uid,
                through: source.through,
                received: source.received,
                owners,
                ended: false,
            });
        }

        let mut agents = vec![];
        for (app, _) in CLIENTS {
            // One account can have an answer on each computer, the one from here first.
            let mut accounts = Vec::<(String, Vec<Client>)>::new();
            for (place, (source, known)) in sources.iter().zip(&computers).enumerate() {
                for mut client in source.rows.clients(app)? {
                    plans::normalize(app, &mut client.plan);
                    // Later answers named the account. Nobody can say whose an unknown one of another
                    // computer is, and it is not the unknown one of this computer.
                    if client.key.is_empty() && (place > 0 || !known.owners(app).is_empty()) {
                        continue;
                    }
                    match accounts.iter_mut().find(|(key, _)| *key == client.key) {
                        Some((_, answers)) => answers.push(client),
                        None => accounts.push((client.key.clone(), vec![client])),
                    }
                }
            }
            agents.extend(accounts.into_iter().map(|(account, answers)| Agent {
                app,
                account,
                signed: false,
                here: false,
                client: united(answers),
            }));
        }

        let mut groups = BTreeMap::<(usize, String, i64), Vec<(usize, Reading)>>::new();
        for (place, (source, known)) in sources.iter().zip(&computers).enumerate() {
            for mut reading in source.rows.readings()? {
                let Some((app, _)) = CLIENTS.iter().find(|(app, _)| app.label() == reading.app)
                else {
                    continue;
                };
                plans::normalize(*app, &mut reading.plan);
                // Only the computer of a reading knows who was signed in there.
                let account = match reading.account.as_str() {
                    "" => known.owners(*app).at(reading.time),
                    account => account,
                };
                if account.is_empty() && place > 0 {
                    continue;
                }
                let same = |agent: &Agent| agent.app == *app && agent.account == account;
                let agent = agents.iter().position(same).unwrap_or_else(|| {
                    agents.push(Agent {
                        app: *app,
                        account: account.to_owned(),
                        signed: false,
                        here: false,
                        client: Client::default(),
                    });
                    agents.len() - 1
                });
                let key = (agent, reading.models.clone(), reading.minutes);
                groups.entry(key).or_default().push((place, reading));
            }
        }
        for ((agent, ..), readings) in &mut groups {
            // The same order on every computer.
            readings.sort_by_key(|(place, reading)| {
                (reading.time, reading.until, computers[*place].uid)
            });
            returns(readings);
            plans::agree(readings);
            // An answer without a plan is one of these readings, unless nothing is used.
            let client = &mut agents[*agent].client;
            if client.plan.is_empty() {
                let told = client.told();
                let same = readings.iter().find(|(_, reading)| reading.time == told);
                client.plan = same.map(|(_, v)| v.plan.clone()).unwrap_or_default();
            }
        }
        groups.retain(|_, rows| !rows.is_empty());
        // By name, and not by the computer that has an account.
        let client = |app: App| CLIENTS.iter().position(|(other, _)| *other == app);
        let mut order: Vec<usize> = (0..agents.len()).collect();
        order.sort_by_cached_key(|&at| (client(agents[at].app), agents[at].account.clone()));
        let moved = |old: usize| order.iter().position(|at| *at == old).expect("an agent");
        groups = (groups.into_iter())
            .map(|((at, models, minutes), rows)| ((moved(at), models, minutes), rows))
            .collect();
        let mut left: Vec<_> = agents.into_iter().map(Some).collect();
        let agents = order
            .iter()
            .filter_map(|&at| left[at].take())
            .collect::<Vec<_>>();
        let only = |(key, readings): (_, Vec<(usize, Reading)>)| {
            let readings = readings.into_iter().map(|(_, reading)| reading);
            (key, readings.collect::<Vec<_>>())
        };
        let groups: BTreeMap<_, _> = groups.into_iter().map(only).collect();

        let mut families = Vec::<Family>::new();
        let mut names = Vec::<(App, &str)>::new();
        for (agent, models, _) in groups.keys() {
            let app = agents[*agent].app;
            if !names.contains(&(app, models)) {
                names.push((app, models));
                let words = words(app, models);
                families.push(Family { app, words });
            }
        }
        let first = groups
            .values()
            .flatten()
            .map(|v| v.resets - v.minutes * MINUTE)
            .min();
        let names: Vec<_> = names
            .iter()
            .map(|(app, v)| (*app, (*v).to_owned()))
            .collect();

        Ok(Self {
            computers,
            agents,
            groups,
            families,
            names,
            first,
        })
    }

    /// The lines, and who is signed in now. `used` has the tokens by computer, then by family.
    fn lines(&mut self, used: &[Vec<Spent>], now: i64) -> Vec<Line> {
        let (here, others) = self.computers.split_first().expect("this computer");
        let awake: Vec<PerClient<bool>> = (others.iter())
            .map(|known| {
                std::array::from_fn(|at| awake(known.through[at], known.received[at], now))
            })
            .collect();
        for agent in &mut self.agents {
            let owners = |known: &Known| known.owners(agent.app).at(now) == agent.account;
            let mut others = others.iter().zip(&awake);
            let client = client(agent.app);
            agent.here = owners(here);
            agent.signed = agent.here
                || others.any(|(known, awake)| {
                    let used = awake[client] && !known.ended;
                    used && !known.owners(agent.app).is_empty() && owners(known)
                });
        }
        self.prepare(used, &awake)
    }

    fn prepare(&self, used: &[Vec<Spent>], awake: &[PerClient<bool>]) -> Vec<Line> {
        let Self {
            computers,
            agents,
            groups,
            names,
            ..
        } = self;
        let mut lines = vec![];
        for ((at, models, minutes), readings) in groups.iter() {
            let (at, minutes) = (*at, *minutes);
            let agent = &agents[at];
            // The first group is the main one. Before the first answer, that is the one for every model.
            let same = agents.iter().filter(|v| v.app == agent.app);
            let mut answers = std::iter::once(agent).chain(same).map(|v| &v.client.groups);
            let first = answers.find_map(|groups| groups.first());
            let main =
                minutes == WEEK && models.as_str() == first.map_or("", |v| v.models.as_str());
            let mut family = names.iter();
            let family = family
                .position(|(app, name)| *app == agent.app && name == models)
                .expect("every limit has a family");

            let mut parts = vec![];
            let mut complete = i64::MAX;
            let client = client(agent.app);
            for (place, (known, used)) in computers.iter().zip(used).enumerate() {
                let owner = known.owners(agent.app);
                let through = known.through[client];
                if let Some(other) = place.checked_sub(1) {
                    // Nobody can say whose its tokens are.
                    if owner.is_empty() {
                        continue;
                    }
                    // Its limits can be newer than its sums, so it can have left the account since.
                    if awake[other][client] && owner.since(&agent.account, through) {
                        complete = complete.min(through);
                    }
                } else if owner.since(&agent.account, through) {
                    complete = complete.min(through);
                }
                let part = |start, end| owner.part(&agent.account, start, end);
                parts.push((place, used[family].share(part)));
            }
            parts.sort_by_key(|(place, _)| computers[*place].uid);
            let spent = Used::new(parts, complete);
            let windows = windows(readings, &spent);
            if !windows.is_empty() {
                lines.push(Line {
                    agent: at,
                    models: models.clone(),
                    minutes,
                    main,
                    spent,
                    windows,
                    known: None,
                });
            }
        }
        lines
    }

    /// Notes for each line how far its use is known, and why more can have been used.
    fn explain(&self, lines: &mut [Line], data: &Books, db: &Connection, now: i64) -> Result<()> {
        for line in lines {
            let agent = &self.agents[line.agent];
            let client = client(agent.app);
            let until = line.spent.complete.min(now);
            let mut behind = None;
            if now - until > HOUR {
                let mut waited = self.computers.iter().enumerate();
                let last = waited.find(|(_, known)| known.through[client] == until);
                let name = last.map(|(place, _)| data.known(place).who());
                behind = name.map(|who| words::waits(until, who, now));
            }
            let missing = |start, end| self.missing(data, db, agent, [start, end], now);
            let windows = line.windows.iter();
            let windows = windows.map(|window| missing(window.start, window.end.min(now)));
            line.known = Some(Reached {
                until,
                behind,
                windows: windows.collect::<Result<_>>()?,
                recent: missing(now - trailing::LOOKBACK, now)?,
            });
        }
        Ok(())
    }

    /// Why the use of an account in a stretch of time can be more than is known. None when it is all.
    fn missing(
        &self,
        data: &Books,
        db: &Connection,
        agent: &Agent,
        [start, end]: [i64; 2],
        now: i64,
    ) -> Result<Option<String>> {
        let client = client(agent.app);
        let mut why = Vec::new();
        for (place, known) in self.computers.iter().enumerate() {
            let owner = known.owners(agent.app);
            if place > 0 && owner.is_empty() {
                continue;
            }
            let (of, through) = (data.known(place), known.through[client]);
            // It used the account when it was seen last, or again after that.
            let on = through < end && owner.since(&agent.account, through.max(start));
            if of.end.is_some() {
                if on && through >= start {
                    why.push(words::gone(of.who(), through));
                }
            } else if let Some(since) = of.silent(through, now).filter(|_| on) {
                why.push(words::quiet(of.who(), since));
            }
            if owner.part(&agent.account, start, end.max(start + 1)) > 0. {
                let notice = of.trouble(agent.app, [start, end], db)?;
                why.extend(notice.and_then(|notice| notice.short(of.who(), now)));
            }
        }
        Ok((!why.is_empty()).then(|| why.join("\n")))
    }
}

fn client(app: App) -> usize {
    let mut clients = CLIENTS.iter();
    let place = clients.position(|(client, _)| *client == app);
    place.expect("every app has limits")
}

impl Known {
    fn owners(&self, app: App) -> &Owners {
        let owners = self.owners.iter().find(|(known, _)| *known == app);
        &owners.expect("every client has owners").1
    }
}
