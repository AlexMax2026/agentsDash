mod collector;
mod compare;
pub mod connection;
mod folders;
mod host;
pub use host::run_desktop;
pub(crate) mod limits;
pub mod link;
pub mod links;
mod prices;
mod rules;
mod store;
mod updates;
mod usage;
mod via;
mod week;

pub use crate::infra::paths::Paths;

use crate::{
    activity::{
        reports::{self, Known, LiveScope, OverviewScope, Scope, States, Trace, coverage},
        totals,
    },
    eval, gateway,
    history::{service::collecting, traffic},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Read, sync::Arc};

/// Current session states; without the resident process, only how they ended is known.
fn states(paths: &Paths, computer: &str) -> Arc<States> {
    Arc::new(States::new(host::sessions_now(paths, computer).as_ref()))
}

pub fn usage(paths: &Paths) -> Result<Value> {
    prices::answer(paths, r#"{"prices":true}"#, |scope| {
        limits::page(paths, scope)
    })
}

pub fn admin(paths: &Paths, op: &str, q: Value) -> Result<Value> {
    // The daily series of a range has the charts of History.
    let edges = (op == "flows" && q["cumulative"] != true)
        .then(|| Vec::<i64>::deserialize(&q["edges"]).ok())
        .flatten();
    let summary = op == "flows"
        && q.get("edges").is_some()
        && q["event"].as_i64().unwrap_or_default() == 0
        && ["session", "project", "search"]
            .iter()
            .all(|k| q[k].as_str().is_none_or(str::is_empty));
    let mut result = if summary {
        let question = coverage::Question::read(&q.to_string());
        let mut answer = traffic::series(paths, q)?;
        // Told each time, also when the numbers did not change.
        coverage::describe(
            paths,
            host::resident(paths).as_ref(),
            &question,
            &mut answer,
        )?;
        answer
    } else {
        gateway::admin::command(
            paths,
            op,
            q,
            gateway::admin::Activity {
                active: collecting,
                event_key: links::event_key,
                event_ids: links::event_ids,
                index_bytes: Paths::store_bytes,
            },
        )?
    };
    if let Some(edges) = edges {
        // A conditional read has the series below `data`, and none when nothing changed.
        let series = match result.get("revision") {
            Some(_) => result.get_mut("data"),
            None => Some(&mut result),
        };
        if let Some(series) = series {
            series["charts"] = reports::wire_charts(&edges, series)?;
        }
    }
    Ok(result)
}

pub fn status(paths: &Paths, sources: bool, traffic: bool) -> Result<Value> {
    let mut status = reports::status(paths, collecting(paths)?, sources)?;
    status["hostname"] = json!(crate::infra::platform::hostname()?);
    if traffic {
        status["traffic"] = json!(gateway::admin::traffic(paths)?);
    }
    Ok(status)
}

fn resources(paths: &Paths, request: &str) -> Result<Value> {
    if !crate::optimize::is_change(request)? {
        return crate::optimize::command(paths, request);
    }
    let answer = host::change(paths, "optimize", serde_json::from_str(request)?)?;
    answer.context("agentsDash is not running.")
}

fn check_dev(paths: &Paths) -> Result<bool> {
    gateway::admin::dev(paths)
}

fn evaluation_input(mut input: impl Read) -> Result<Value> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    let mut data = Vec::new();
    input.by_ref().take(LIMIT).read_to_end(&mut data)?;
    // Finish draining even malformed or oversized requests before replying to the host.
    let extra = std::io::copy(&mut input, &mut std::io::sink())?;
    anyhow::ensure!(extra == 0, "Evaluation input exceeds the 8 MiB limit.");
    Ok(serde_json::from_slice(&data)?)
}

/// The resident process changes the library, because it also runs the jobs.
fn evaluation(paths: &Paths, op: &str, q: Value) -> Result<Value> {
    if !eval::changes(op) {
        return eval::answer(paths, op, &q);
    }
    let q = eval::prepare(op, q)?;
    let answer = host::change(paths, "evaluation", json!({"op":op,"data":q}))?;
    answer.context("agentsDash is not running.")
}

#[cfg(target_os = "macos")]
const DESKTOP: &str = " | host status/pause/resume/calibrate/clear/sync | host quit [--now] | \
    host configure/decide/start-evaluation/pause-evaluation/resume-evaluation/cancel-evaluation < JSON | \
    network | via codex/claude/agy";
#[cfg(windows)]
const DESKTOP: &str = " | network | via codex/claude/agy";

const HELP: &str = "agentsdash watch | capabilities | collector-status [--sources] [--traffic] | scan [--all] | optimize JSON | compare | report JSON | export JSON | live JSON | \
     live-usual JSON | overview JSON | menu-summary live/panel/day [JSON] | annual | work-hours JSON | rules < JSON | catalog | detail JSON | \
     trail JSON | inspect ID | computers | store verify | \
     store dump (--day YYYY-MM-DD | --app APP --thread ID) [--limit N] | limits | usage JSON | \
     prices-refresh JSON | set-price JSON | eval OP < JSON | hub status | \
     hub flows/body < JSON | software-update modern/classic/windows status/auto/check/enable/disable/ignore/restore [version]";

pub fn dispatch(args: &[String], out: impl std::io::Write) -> Result<Option<Value>> {
    dispatch_with_input(args, std::io::stdin().lock(), out)
}

pub fn dispatch_with_input(
    args: &[String],
    stdin: impl std::io::Read,
    out: impl std::io::Write,
) -> Result<Option<Value>> {
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    if matches!(arg(1), "" | "help" | "--help") {
        println!("{HELP}{DESKTOP}");
        return Ok(None);
    }
    let paths = Paths::from_env()?;
    dispatch_for_paths(&paths, args, stdin, out)
}

pub(crate) fn dispatch_for_paths(
    paths: &Paths,
    args: &[String],
    stdin: impl std::io::Read,
    out: impl std::io::Write,
) -> Result<Option<Value>> {
    dispatch_checked(paths, args, stdin, out).inspect_err(|error| {
        // The next start of the writer looks at the whole file.
        if let Ok(folder) = crate::history::Folder::new(&paths.state) {
            folder.suspect(error);
        }
    })
}

fn dispatch_checked(
    paths: &Paths,
    args: &[String],
    mut stdin: impl std::io::Read,
    out: impl std::io::Write,
) -> Result<Option<Value>> {
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let described = |answer: &mut Value| -> Result<()> {
        let question = coverage::Question::read(arg(2));
        coverage::describe(paths, host::resident(paths).as_ref(), &question, answer)
    };
    let mut input = || serde_json::from_reader::<_, Value>(&mut stdin);
    let mut value = match arg(1) {
        "software-update" => updates::command(&paths.state, &args[2..])?,
        "optimize" => resources(paths, arg(2))?,
        "eval" => match evaluation_input(&mut stdin) {
            Ok(payload) => evaluation(paths, arg(2), payload),
            Err(error) => Err(error),
        }
        .unwrap_or_else(|error| json!({"error":error.to_string()})),
        "eval-score" => eval::score(paths, arg(2).parse()?)?,
        "hub" => match arg(2) {
            "status" => admin(paths, "status", json!({}))?,
            op @ ("flows" | "body") => admin(paths, op, input()?)?,
            _ => anyhow::bail!("Use agentsdash host to change the gateway."),
        },
        // The resident process owns settings, schedules and collection. Ask it to change them.
        #[cfg(target_os = "macos")]
        "host" => match arg(2) {
            "status" => host::status(paths)?,
            op @ ("pause" | "resume" | "calibrate" | "clear") => host::ask(paths, op, json!({}))?,
            "sync" => host::ask(paths, "link-sync", json!({}))?,
            // Without --now, a paid evaluation request in flight is settled first.
            "quit" => host::ask(paths, "quit", json!({"now":arg(3) == "--now"}))?,
            op => host::ask(paths, op, input()?)?,
        },
        "capabilities" => {
            ensure!(args.len() == 2, "Expected: capabilities");
            let status = status(paths, true, false);
            let rows = status.as_ref().ok().and_then(|s| s["sources"].as_array());
            let rows = rows.map(Vec::as_slice).unwrap_or_default();
            json!({
                "index": if status.is_ok() { "readable" } else { "unavailable" },
                "active": status.as_ref().ok().map(|s| &s["active"]),
                "agents": limits::capabilities(paths, rows),
            })
        }
        "collector-status" => {
            let flags = args.get(2..).unwrap_or_default();
            ensure!(
                flags
                    .iter()
                    .all(|flag| ["--sources", "--traffic"].contains(&&**flag)),
                "Expected: collector-status [--sources] [--traffic]"
            );
            let has = |name: &str| flags.iter().any(|flag| flag == name);
            status(paths, has("--sources"), has("--traffic"))?
        }
        "via" => {
            via::launch(paths, arg(2), args.get(3..).unwrap_or_default())?;
            return Ok(None);
        }
        "scan" => json!({"parsed":collector::once(paths,arg(2)=="--all")?}),
        "compare" => json!(totals::preview(paths)?),
        "store" => {
            store::command(paths, args.get(2..).unwrap_or_default(), out)?;
            return Ok(None);
        }
        "watch" => return host::watch(paths.clone()).map(|()| None),
        "report" | "export" => {
            let (mut scope, book) = prices::scope::<Scope>(paths, arg(2))?;
            let active = collecting(paths)?;
            let usage = usage::evaluations(paths, &scope)?;
            // Unchanged replies still include evaluation usage in the total.
            scope.with_total = usage.is_some();
            scope.states = states(paths, &scope.computer);
            let evaluations = |result: &mut Value| usage::include_evaluations(usage, result);
            if arg(1) == "export" {
                let enrich = |result: &mut Value| {
                    evaluations(result);
                    described(result)
                };
                reports::export(paths, &scope, active, enrich, out)?;
                return Ok(None);
            }
            let mut result = reports::report(paths, &scope, active)?;
            evaluations(&mut result);
            if let Some(book) = book {
                book.annotate(&mut result);
            }
            result
        }
        "live" => {
            let active = collecting(paths)?;
            prices::answer(paths, arg(2), |scope: &LiveScope| {
                let known = Known {
                    usual: week::usual(paths, scope.prices.as_ref()),
                    marks: host::marks(paths)?,
                    // The resident process asks for its own sessions, and it knows the others.
                    now: (scope.records.is_none())
                        .then(|| host::sessions_now(paths, ""))
                        .flatten(),
                };
                reports::live(paths, scope, active, &known)
            })?
        }
        "menu-summary" => {
            let mode = arg(2);
            let hours: Vec<i64> = if mode == "day" {
                serde_json::from_str(arg(3))?
            } else {
                Vec::new()
            };
            let mut summary = reports::menu_summary(paths, mode, &hours, collecting(paths)?)?;
            if mode == "panel" {
                limits::left(paths, &mut summary)?;
            }
            summary
        }
        "overview" => {
            let active = collecting(paths)?;
            let (mut scope, book) = prices::scope::<OverviewScope>(paths, arg(2))?;
            scope.states = states(paths, &scope.computer);
            let mut overview = reports::overview(paths, &scope, active)?;
            limits::left(paths, &mut overview)?;
            if let Some(book) = book {
                book.annotate(&mut overview);
            }
            overview
        }
        "limits" => match arg(2) {
            // Only the resident process follows the clients. Both tell what they said last.
            "" | "--follow" => limits::stored(paths)?,
            _ => anyhow::bail!("Expected: limits [--follow]"),
        },
        "usage" => prices::answer(paths, arg(2), |scope| limits::page(paths, scope))?,
        "prices-refresh" => prices::refresh(paths, &serde_json::from_str::<Vec<_>>(arg(2))?)?,
        "set-price" => prices::set(paths, serde_json::from_str(arg(2))?)?,
        "annual" => reports::annual(paths, chrono::Local::now())?,
        "work-hours" => reports::work(paths, &serde_json::from_str(arg(2))?)?,
        "live-usual" => prices::answer(paths, arg(2), |scope| reports::usual(paths, scope))?,
        "rules" => serde_json::from_reader::<_, rules::Labels>(&mut stdin)?.resolve(),
        "catalog" => reports::catalog(paths)?,
        "computers" => {
            let mut answer = json!({"computers": reports::computers(paths)?});
            answer["history"] = coverage::settings(paths, host::resident(paths).as_ref())?;
            answer
        }
        "network" => crate::infra::sockets::connections()?,
        "detail" => {
            let mut trace: Trace = serde_json::from_str(arg(2))?;
            trace.states = states(paths, &trace.computer);
            reports::detail(paths, &trace)?
        }
        "trail" => reports::trail(paths, &serde_json::from_str(arg(2))?)?,
        "inspect" => reports::inspect(paths, arg(2))?,
        _ => anyhow::bail!("Unknown command. Run agentsdash help."),
    };
    // The usage report says it itself, and an export has it already.
    let page = matches!(
        arg(1),
        "report"
            | "detail"
            | "trail"
            | "inspect"
            | "overview"
            | "work-hours"
            | "catalog"
            | "live"
            | "live-usual"
    );
    if page && value.is_object() {
        described(&mut value)?;
    }
    Ok(Some(value))
}
