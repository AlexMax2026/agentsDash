//! What is left of each subscription, and what was left before. A client says it when asked, and its
//! logs hold some of it.
//!
//! ```text
//! clients -- ask -+-> history -> Book -+-> left    Overview
//! logs -----------'                    +-> page    Usage, with the tokens
//!                                      `-> stored  the command line
//! ```
//!
//! A limit belongs to an account and not to a computer. Each computer keeps who was signed in when, and
//! the page finds the account of its tokens that way, because most logs do not name it. The books of
//! other computers are in the history too.
//!
//! The resident process asks while the agents work. A visible page asks too, unless the last answer is
//! still new.
mod book;
mod left;
mod page;

use crate::{
    activity::adapters::App,
    history::{
        store::read::Snapshot,
        write::{
            observations::{Observations, Quota, Reading},
            queue::Queue,
        },
    },
    infra::{
        now,
        paths::Paths,
        program::{Output, Program, converse, run},
        signal::Signal,
    },
};
use anyhow::Result as Outcome;
use book::Book;
pub(super) use left::left;
pub(super) use page::page;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, process::Command, thread, time::Duration};

const WAIT: Duration = Duration::from_secs(30);
/// How often a client is asked while it works.
const OFTEN: Duration = Duration::from_secs(5 * 60);
/// How often it is asked otherwise. The subscription can be in use on another computer.
const SELDOM: i64 = 60 * 60_000;
/// An answer is as good as a new one for this long.
const FRESH: i64 = 4 * 60_000;
/// The first answer can wait until the start of the app is over.
const SETTLE: Duration = Duration::from_secs(60);
const HOURS: i64 = 5 * 60;
const WEEK: i64 = 7 * 24 * 60;
/// Without a word for this long, another computer counts as not in use. No limit lasts longer, so the
/// current one would otherwise never get a size again.
const QUIET: i64 = WEEK * 60_000;

/// Whether another computer counts as in use. A `through` of 0 says that nobody knows yet how far its
/// data goes. Then no size is shown for its account, instead of one that is too small.
fn awake(through: i64, received: i64, now: i64) -> bool {
    through == 0 || now - received <= QUIET
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Limit {
    time: i64,
    used: f64,
    minutes: i64,
    resets: Option<i64>,
}

/// Limits that the same models share. The first group is the main one, and the shortest limit is first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Group {
    /// Empty when the limits cover every model.
    models: String,
    limits: Vec<Limit>,
}

/// A reset that the user can trigger once, before the limit resets on its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Credit {
    title: String,
    expires: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Client {
    asked: i64,
    /// Why the last question got no answer. The rest is from the answer before.
    issue: Option<String>,
    /// What tells the account from others, the same on every computer: the ID that the client gives, or
    /// the email address when it has none. One address can have two accounts. Empty when not told.
    key: String,
    /// The email address and the plan. Empty when not told.
    account: String,
    plan: String,
    groups: Vec<Group>,
    credits: Vec<Credit>,
}

impl Client {
    /// When it told its limits. A question without an answer only moves `asked`.
    fn told(&self) -> i64 {
        let limits = self.groups.iter().flat_map(|group| &group.limits);
        limits.map(|limit| limit.time).max().unwrap_or(0)
    }
}

/// Whether a limit that was seen counts beside an answer, which had every limit when it was told.
/// `known` is the same limit in the answer.
fn counts(seen: &Limit, known: Option<&Limit>, told: i64) -> bool {
    match known {
        Some(known) => seen.time > known.time,
        // The answer would have it. It belongs to another account or an earlier plan.
        None => seen.time >= told,
    }
}

/// The newest answer of several computers about one account, this computer first.
fn united(mut answers: Vec<Client>) -> Client {
    let told = answers.iter().map(Client::told).max().unwrap_or(0);
    let newest = answers.iter().position(|answer| answer.told() == told);
    // A failing question shows once the numbers are old, but not while another computer keeps them
    // fresh.
    let old = answers.iter().filter(|answer| answer.asked - told > SELDOM);
    let failing = old.max_by_key(|answer| answer.asked);
    let failing = failing.and_then(|answer| answer.issue.clone());
    let mut newest = answers.swap_remove(newest.expect("an account has an answer"));
    newest.issue = newest.issue.or(failing);
    newest
}

type Groups = Result<Vec<Group>, &'static str>;
type Answer = Result<Client, &'static str>;
type Ask = fn(&Paths, &Program) -> Answer;

const CLIENTS: [(App, Ask); 3] = [(App::Codex, codex), (App::Claude, claude), (App::Agy, agy)];
const MISSING: &str = "Not installed";

fn installed(paths: &Paths, app: App) -> Option<Program> {
    let name = match app {
        App::Codex => "codex",
        App::Claude => "claude",
        App::Agy => "agy",
    };
    Program::installed(paths, name).next()
}

/// Report only coarse outcomes. A previous answer says nothing about the current sign-in.
pub(super) fn capabilities(paths: &Paths, rows: &[Value]) -> Vec<Value> {
    let book = Book::told(paths);
    CLIENTS
        .into_iter()
        .map(|(app, _)| {
            let row = rows.iter().find(|row| row["app"] == app.label());
            let last = match &book {
                Ok(book) => book.client(app).ok(),
                Err(_) => None,
            };
            let state = match &last {
                None => "unavailable",
                Some(None) => "notChecked",
                Some(Some(client)) => match client.issue.as_deref() {
                    None if !client.groups.is_empty() => "reported",
                    Some(MISSING) => "missing",
                    Some("Not signed in") => "signInRequired",
                    Some("Not signed in with a subscription") => "subscriptionRequired",
                    Some(
                        "Update Claude Code to see its limits"
                        | "Update Antigravity to see its limits",
                    ) => "updateRequired",
                    Some("Not reported") => "notReported",
                    _ => "unavailable",
                },
            };
            let detected = installed(paths, app).is_some();
            json!({
                "app":app.label(),
                "source":paths.source_access(app),
                "files":row.map_or(0, |r| r["files"].as_i64().unwrap_or(0)),
                "lastScan":row.map(|r| &r["scanned"]),
                "failures":row.map(|r| &r["failures"]),
                "polling":row.is_some_and(|r| r["status"] == "Polling"),
                "cli":if detected { "detected" } else { "missing" },
                "lastLimits":{"state":state, "checkedAt":last.flatten().map(|c| c.asked)},
            })
        })
        .collect()
}

impl Client {
    fn installation_changed(&self, present: bool) -> bool {
        let previously_present = self.issue.as_deref() != Some(MISSING);
        previously_present != present
    }

    /// A user returning after signing in should not wait for a successful answer's full
    /// cache interval. Repeated failures stay rate limited.
    fn due(&self, time: i64, present: bool) -> bool {
        let age = time - self.asked;
        self.installation_changed(present)
            || !(0..FRESH).contains(&age)
            || (present && self.issue.is_some() && age >= 30_000)
    }
}

/// What the clients said last that is not in their logs, without asking any.
pub(super) fn stored(paths: &Paths) -> Outcome<Value> {
    let book = Book::told(paths)?;
    let mut answers = BTreeMap::new();
    for app in [App::Claude, App::Agy] {
        let client = book.client(app)?.unwrap_or_default();
        answers.insert(
            app.label(),
            json!({"groups":client.groups,"issue":client.issue}),
        );
    }
    Ok(json!(answers))
}

pub(super) fn visible(paths: &Paths, history: &Queue) -> Outcome<()> {
    let time = now();
    refresh(paths, history, |_, last, present| {
        last.is_none_or(|last| last.due(time, present))
    })
}

/// Ask the clients that are due, all at once. None of these questions reaches a model.
fn refresh(
    paths: &Paths,
    history: &Queue,
    due: impl Fn(App, Option<&Client>, bool) -> bool,
) -> Outcome<()> {
    // Re-evaluate due after an in-flight background request has saved its answer.
    static REFRESH: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _serial = REFRESH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let book = Book::told(paths)?;
    let mut asked = vec![];
    for (app, ask) in CLIENTS {
        let last = book.client(app)?;
        let program = installed(paths, app);
        if due(app, last.as_ref(), program.is_some()) {
            asked.push((app, ask, program, last.unwrap_or_default()));
        }
    }
    if asked.is_empty() {
        return Ok(());
    }
    let answers = thread::scope(|scope| {
        let asked = asked.into_iter();
        let asked: Vec<_> = asked
            .map(|(app, ask, program, last)| {
                let answer = program.map(|program| scope.spawn(move || ask(paths, &program)));
                (app, last, answer)
            })
            .collect();
        let answers = asked.into_iter();
        answers
            .map(|(app, last, answer)| {
                let result = answer.map_or(Err(MISSING), |task| {
                    task.join().unwrap_or(Err("Did not answer"))
                });
                (app, last, result)
            })
            .collect::<Vec<_>>()
    });
    let mut seen = Observations::default();
    for (app, last, answer) in answers {
        let asked = now();
        // The reported quota can be anonymous even when the page can
        // associate the answer with a previously signed-in account.
        let reported_key = answer.as_ref().ok().map(|c| c.key.clone());
        let client = match answer {
            Ok(answer) => known(&book, app, answer, last)?,
            Err(issue) => Client {
                issue: Some(issue.into()),
                ..last
            },
        };
        let client = Client { asked, ..client };
        seen.merge(observed(app, &client, reported_key.as_deref(), asked)?);
    }
    history.answer(seen)
}

/// An answer as the history keeps it. `reported` is the account that the client named, empty when it
/// did not, and None when it did not answer.
fn observed(
    app: App,
    client: &Client,
    reported: Option<&str>,
    asked: i64,
) -> Outcome<Observations> {
    let mut seen = Observations::default();
    if let Some(account) = reported {
        for group in &client.groups {
            for limit in &group.limits {
                let quota = Quota {
                    app,
                    account,
                    models: &group.models,
                    minutes: book::length(limit),
                };
                seen.observe(quota, Reading::of(limit, &client.plan));
            }
        }
        if !account.is_empty() {
            seen.sign(app, asked, account, None, false);
        }
    }
    seen.account(app, &client.key, &serde_json::to_value(client)?)?;
    Ok(seen)
}

impl Reading {
    fn of(limit: &Limit, plan: &str) -> Self {
        Self {
            time: limit.time,
            tenths: (limit.used * 10.).round() as i64,
            reset_minute: limit.resets.map(|ms| ms.saturating_add(30_000) / 60_000),
            plan: plan.into(),
            until: limit.time,
        }
    }
}

/// An answer without an account is taken as one for the account before, but does not count as a sign that
/// it is still signed in.
fn known(book: &Book, app: App, answer: Client, last: Client) -> Outcome<Client> {
    if !answer.key.is_empty() {
        return Ok(answer);
    }
    let key = book.rows().signed(app)?.pop().map(|(_, key)| key);
    let key = key.unwrap_or_default();
    let account = if answer.account.is_empty() && key == last.key {
        last.account
    } else {
        answer.account
    };
    Ok(Client {
        key,
        account,
        ..answer
    })
}

pub(super) fn watch(
    paths: &Paths,
    signal: &Signal,
    history: &Queue,
    collecting: impl Fn() -> bool,
) {
    signal.wait(SETTLE);
    while !signal.stopped() {
        if collecting()
            && let Err(error) = follow(paths, history)
        {
            eprintln!("Could not record the limits: {error}");
        }
        signal.wait(OFTEN);
    }
}

fn follow(paths: &Paths, history: &Queue) -> Outcome<()> {
    let snapshot = Snapshot::open(&paths.store())?;
    let mut worked = vec![];
    for (app, _) in CLIENTS {
        worked.push((app, snapshot.last_event(app)?));
    }
    let time = now();
    refresh(paths, history, |app, last, present| {
        let work = worked.iter().find(|(name, _)| *name == app);
        // Without a session there is no reason to believe that the user has this client.
        let Some(work) = work.and_then(|(_, work)| *work) else {
            return false;
        };
        last.is_none_or(|last| {
            let age = time - last.asked;
            age >= SELDOM
                || (age >= FRESH && work > last.asked)
                || last.installation_changed(present)
        })
    })
}

fn ask(
    paths: &Paths,
    program: &Program,
    input: &str,
    set: impl FnOnce(&mut Command),
) -> Result<String, &'static str> {
    let mut cmd = program.command();
    // Not a project folder, so the client finds no instructions or settings to load.
    cmd.current_dir(&paths.state);
    set(&mut cmd);
    said(run(cmd, input, WAIT))
}

fn said(output: Outcome<Option<Output>>) -> Result<String, &'static str> {
    match output {
        Ok(Some(out)) if out.text.trim().is_empty() => {
            let issue = out.problem.to_ascii_lowercase();
            if ["sign in", "log in", "not signed in", "not logged in"]
                .iter()
                .any(|phrase| issue.contains(phrase))
            {
                Err("Not signed in")
            } else {
                Err("Did not answer")
            }
        }
        Ok(Some(out)) => Ok(out.text),
        Ok(None) | Err(_) => Err("Did not answer"),
    }
}

fn codex(paths: &Paths, program: &Program) -> Answer {
    let mut cmd = program.command();
    cmd.current_dir(&paths.state).arg("app-server");
    let info = json!({"name":"agentsdash","version":env!("CARGO_PKG_VERSION")});
    let input = [
        json!({"id":0,"method":"initialize","params":{"clientInfo":info}}),
        json!({"method":"initialized"}),
        json!({"id":1,"method":"account/read","params":{"refreshToken":false}}),
        json!({"id":2,"method":"account/rateLimits/read"}),
    ];
    let input = input.map(|line| format!("{line}\n")).concat();
    // The answers can come in another order than the questions.
    let mut open = vec![1, 2];
    let last = |line: &str| {
        let line: Value = serde_json::from_str(line).unwrap_or_default();
        open.retain(|id| line["id"] != *id || !line["method"].is_null());
        open.is_empty()
    };
    match converse(cmd, &input, WAIT, last) {
        Ok(Some(text)) => codex_answer(&text, now()),
        Ok(None) | Err(_) => Err("Did not answer"),
    }
}

fn codex_answer(text: &str, now: i64) -> Answer {
    let replies: Vec<Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let reply = |id: i64| {
        let found = replies
            .iter()
            .find(|v| v["id"] == id && v["method"].is_null());
        found.map_or(&Value::Null, |v| &v["result"])
    };
    // Only a successful account response with an explicit null means signed out.
    let account = reply(1).get("account").ok_or("Did not answer")?;
    // The logs of its sessions have the same ID.
    let key = &reply(1)["workspaceRouting"]["chatgptAccountId"];
    if account.is_null() {
        return Err("Not signed in");
    }
    let limits = reply(2);
    let main = &limits["rateLimits"];
    let some = limits["rateLimitsByLimitId"].as_object();
    let some = some.into_iter().flatten();
    let some = some.filter(|(id, _)| main["limitId"] != id.as_str());
    let some = some.map(|(id, v)| (v["limitName"].as_str().unwrap_or(id), v));
    let groups = std::iter::once(("", main)).chain(some).map(|(models, v)| {
        let limits = [&v["primary"], &v["secondary"]].into_iter();
        let mut limits: Vec<_> = limits
            .filter_map(|v| {
                Some(Limit {
                    time: now,
                    used: v["usedPercent"].as_f64()?,
                    minutes: v["windowDurationMins"].as_i64()?,
                    resets: v["resetsAt"].as_i64().map(|s| s * 1000),
                })
            })
            .collect();
        limits.sort_by_key(|v| v.minutes);
        Group {
            models: models.into(),
            limits,
        }
    });
    let credits = limits["rateLimitResetCredits"]["credits"].as_array();
    let credits = credits.into_iter().flatten();
    let credits = credits
        .filter(|v| v["status"] == "available")
        .map(|v| Credit {
            title: v["title"].as_str().unwrap_or("Reset").into(),
            expires: v["expiresAt"].as_i64().map(|s| s * 1000),
        });
    Ok(Client {
        key: key.as_str().unwrap_or_default().into(),
        account: account["email"].as_str().unwrap_or_default().into(),
        plan: plan_id(&[&account["planType"], &main["planType"]]),
        groups: reported(groups)?,
        credits: credits.collect(),
        ..Client::default()
    })
}

pub(crate) fn plan_id(fields: &[&Value]) -> String {
    fields
        .iter()
        .filter_map(|v| v.as_str())
        .map(str::trim)
        .find(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn claude(paths: &Paths, program: &Program) -> Answer {
    let question = json!({"type":"control_request","request_id":"limits",
        "request":{"subtype":"get_usage","skip_behaviors":true}});
    let text = ask(paths, program, &format!("{question}\n"), |cmd| {
        // Claude Code leaves the limits out when nonessential traffic is off.
        cmd.env("DISABLE_AUTOUPDATER", "1")
            .args(["-p", "--input-format", "stream-json"])
            .args(["--output-format", "stream-json", "--verbose"])
            .args(["--setting-sources", "", "--tools", ""])
            .args(["--strict-mcp-config", "--disable-slash-commands"])
            .args(["--no-session-persistence", "--no-chrome"]);
    })?;
    let usage = claude_usage(&text)?;
    let groups = claude_limits(&usage, now())?;
    let text = ask(paths, program, "", |cmd| {
        cmd.env("DISABLE_AUTOUPDATER", "1")
            .args(["auth", "status", "--json"]);
    });
    // Older versions do not tell who is signed in.
    let who: Value = serde_json::from_str(&text.unwrap_or_default()).unwrap_or_default();
    Ok(Client {
        key: who["orgId"].as_str().unwrap_or_default().into(),
        account: who["email"].as_str().unwrap_or_default().into(),
        plan: plan_id(&[
            &who["planTier"],
            &usage["plan_tier"],
            &who["subscriptionType"],
            &usage["subscription_type"],
        ]),
        groups,
        ..Client::default()
    })
}

fn claude_usage(text: &str) -> Result<Value, &'static str> {
    let mut reply = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|v| v["type"] == "control_response")
        .ok_or("Did not answer")?;
    let reply = &mut reply["response"];
    if reply["subtype"] != "success" {
        return Err("Update Claude Code to see its limits");
    }
    Ok(reply["response"].take())
}

fn claude_limits(reply: &Value, now: i64) -> Groups {
    if reply["rate_limits_available"] != true {
        return Err("Not signed in with a subscription");
    }
    let limits = &reply["rate_limits"];
    let limit = |v: &Value, used: &str, minutes| {
        Some(Limit {
            time: now,
            used: v[used].as_f64()?,
            minutes,
            resets: time(&v["resets_at"]),
        })
    };
    let every = [("five_hour", HOURS), ("seven_day", WEEK)]
        .into_iter()
        .filter_map(|(name, minutes)| limit(&limits[name], "utilization", minutes))
        .collect();
    let some = limits["limits"].as_array().into_iter().flatten();
    let some = some.filter(|v| v["group"] == "weekly").filter_map(|v| {
        Some(Group {
            models: v["scope"]["model"]["display_name"].as_str()?.into(),
            limits: vec![limit(v, "percent", WEEK)?],
        })
    });
    let every = Group {
        models: String::new(),
        limits: every,
    };
    reported(std::iter::once(every).chain(some))
}

fn agy(paths: &Paths, program: &Program) -> Answer {
    // Only its log names the account. Every start would leave another one behind in its own folder.
    let log = paths.state.join(format!("agy-{}.log", std::process::id()));
    let text = ask(paths, program, "", |cmd| {
        cmd.arg("--log-file").arg(&log).args(["usage", "--json"]);
    });
    let log_text = fs::read_to_string(&log).unwrap_or_default();
    let _ = fs::remove_file(&log);
    agy_answer(&text?, &log_text, now())
}

fn agy_answer(text: &str, log: &str, now: i64) -> Answer {
    let reply: Value =
        serde_json::from_str(text).map_err(|_| "Update Antigravity to see its limits")?;
    let data = &reply["command"]["data"];
    let (account, tier) = agy_account(log);
    Ok(Client {
        key: account.into(),
        account: account.into(),
        // Some releases report only an auth method and bucket names. Neither identifies a tier.
        plan: plan_id(&[&data["tier"], &data["plan"], &Value::from(tier)]),
        groups: agy_limits(data, now)?,
        ..Client::default()
    })
}

fn agy_account(log: &str) -> (&str, &str) {
    let Some((_, fields)) = log.rsplit_once("applyAuthResult: email=") else {
        return ("", "");
    };
    let mut fields = fields.lines().next().unwrap_or_default().split(',');
    let email = fields.next().unwrap_or_default().split_whitespace().next();
    let tier = fields.find_map(|field| field.trim().strip_prefix("tier="));
    (email.unwrap_or_default(), tier.unwrap_or_default())
}

fn agy_limits(data: &Value, now: i64) -> Groups {
    let groups = data["groups"].as_array();
    reported(groups.into_iter().flatten().map(|group| {
        let buckets = group["buckets"].as_array().into_iter().flatten();
        let mut limits: Vec<_> = buckets
            .filter_map(|v| {
                Some(Limit {
                    time: now,
                    used: (1. - v["remaining_fraction"].as_f64()?) * 100.,
                    minutes: match v["window"].as_str()? {
                        "5h" => HOURS,
                        "weekly" => WEEK,
                        _ => return None,
                    },
                    resets: time(&v["reset_time"]),
                })
            })
            .collect();
        limits.sort_by_key(|v| v.minutes);
        Group {
            models: group["name"].as_str().unwrap_or_default().into(),
            limits,
        }
    }))
}

fn reported(groups: impl Iterator<Item = Group>) -> Groups {
    let groups: Vec<_> = groups.filter(|v| !v.limits.is_empty()).collect();
    if groups.is_empty() {
        return Err("Not reported");
    }
    Ok(groups)
}

fn time(v: &Value) -> Option<i64> {
    let time = chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok()?;
    Some(time.timestamp_millis())
}
