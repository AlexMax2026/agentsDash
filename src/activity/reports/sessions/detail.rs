//! Turn navigation and response trees use the same correlation and byte directions
//! as request export. Page roots only after pairing, never split a call from its result.
use super::{
    super::{Scope, events::Bytes, metrics::Bucket, parts::Named, report_lost},
    nodes::{breakdown, nodes},
    source,
    trail::{Trace, find, name_events, visible},
};
use crate::{
    activity::adapters::{App, Usage},
    history::store::{
        Anchor, CALL, EMPTY, ERROR, Fact, Kind, LINKED, REQUEST, RESPONSE, TURN,
        ids::{self, EventId},
        link::{CLASSES, runs_command},
        read::{Adder, Events, Part, Snapshot},
        rollup::Counted,
    },
    infra::paths::Paths,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

struct Turn {
    /// The number of its ID.
    turn: u32,
    first: i64,
    last: i64,
    number: Option<usize>,
    anchor: i64,
    selected: bool,
    preceding: usize,
}

/// The turns that the page can show. `facts` are those of the whole session, because a turn keeps its
/// number whatever the range is.
fn turns(all: &Events, facts: &[&Fact], f: &Trace, anchor: Option<i64>) -> Result<Vec<Turn>> {
    struct Group<'a> {
        first: &'a Fact,
        last: i64,
        latest: Option<&'a Fact>,
        selected: bool,
        preceding: usize,
    }
    let mut groups = HashMap::<u32, Group>::new();
    for &fact in facts {
        let group = groups.entry(fact.refs[TURN]).or_insert(Group {
            first: fact,
            last: fact.time,
            latest: None,
            selected: false,
            preceding: 0,
        });
        group.last = fact.time;
        if (f.start..end(f)).contains(&fact.time) {
            if group.latest.is_none_or(|latest| latest.seq < fact.seq) {
                group.latest = Some(fact);
            }
            group.selected |= Some(all.id(fact)?) == anchor;
        }
        group.preceding += usize::from(fact.kind == Kind::Usage && fact.time < f.start);
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(_, group)| (group.first.time, group.first.seq));
    let mut turns = Vec::new();
    let mut ordinal = 0;
    for (turn, group) in groups {
        let key = all.text(turn);
        let number = (!key.is_empty() && !key.starts_with("auto-compact-")).then(|| {
            ordinal += 1;
            ordinal
        });
        if let Some(latest) = group.latest {
            turns.push(Turn {
                turn,
                first: group.first.time,
                last: group.last,
                number,
                anchor: all.id(latest)?,
                selected: group.selected,
                preceding: group.preceding,
            });
        }
    }
    Ok(turns)
}

fn end(f: &Trace) -> i64 {
    if f.end == 0 { i64::MAX } else { f.end }
}

struct Node<'a> {
    fact: &'a Fact,
    time: i64,
    root: i64,
    parent: Option<i64>,
    link: &'static str,
    number: Option<usize>,
    incoming: bool,
    content: Option<&'static str>,
    counted: bool,
}

#[derive(Default)]
struct Tree<'a> {
    nodes: HashMap<i64, Node<'a>>,
    calls: HashMap<u32, Vec<i64>>,
    results: HashMap<u32, Vec<i64>>,
    commands: HashSet<i64>,
    executions: Vec<(i64, u32, Option<i64>)>,
    failures: usize,
    terminal: Option<i64>,
    responses: usize,
    reasoning: Option<i64>,
    incomplete: bool,
}

impl<'a> Tree<'a> {
    fn add(&mut self, app: App, fact: &'a Fact, id: i64, anchor: i64, counted: bool) {
        let call = fact.refs[CALL];
        let number = match fact.kind {
            Kind::Usage => {
                let usage = fact.usage.as_deref().cloned().unwrap_or_default();
                self.reasoning = match (self.responses, self.reasoning, usage.reasoning) {
                    (0, _, value) => value,
                    (_, Some(a), Some(b)) => a.checked_add(b),
                    _ => None,
                };
                self.incomplete |=
                    [usage.input, usage.read, usage.write, usage.output].contains(&None);
                self.responses += 1;
                Some(self.responses)
            }
            Kind::Turn => {
                self.terminal = Some(id);
                None
            }
            Kind::Execution => {
                let failed = fact.label == ERROR || fact.exit.is_some_and(|n| n != 0);
                self.failures += usize::from(failed);
                self.executions.push((id, call, fact.started));
                None
            }
            Kind::ToolResult if call != EMPTY => {
                // Codex reports a failure with the command or tool, the other apps with the result.
                self.failures += usize::from(fact.label == ERROR);
                self.results.entry(call).or_default().push(id);
                None
            }
            kind if kind.is_tool() && call != EMPTY => {
                if app == App::Codex && runs_command(app, fact) {
                    self.commands.insert(id);
                }
                self.calls.entry(call).or_default().push(id);
                None
            }
            _ => None,
        };
        let link = if id == anchor {
            ""
        } else if fact.refs[RESPONSE] != EMPTY {
            "Response ID"
        } else if fact.refs[LINKED] != EMPTY || fact.refs[REQUEST] == EMPTY {
            "Inferred"
        } else {
            "Request reference"
        };
        self.nodes.insert(
            id,
            Node {
                fact,
                time: fact.time,
                root: anchor,
                parent: (id != anchor).then_some(anchor),
                link,
                number,
                incoming: fact.kind.received(),
                content: fact.bytes.map(|_| CLASSES[usize::from(fact.class)]),
                counted,
            },
        );
    }

    fn attach(&mut self, id: i64, call: i64, link: &'static str) {
        let root = self.nodes[&call].root;
        let node = self.nodes.get_mut(&id).unwrap();
        // Never override a conflicting explicit association.
        if node.root == id || node.root == root {
            node.root = root;
            node.parent = Some(call);
            node.link = link;
        }
    }

    fn pair(&mut self) {
        let mut intervals = Vec::new();
        for (key, results) in std::mem::take(&mut self.results) {
            let Some(&[call]) = self.calls.get(&key).map(Vec::as_slice) else {
                continue;
            };
            if let [result] = *results.as_slice() {
                self.attach(result, call, "Call ID");
                if self.commands.contains(&call) && self.nodes[&result].parent == Some(call) {
                    intervals.push((self.nodes[&call].time, self.nodes[&result].time, call));
                }
            }
        }
        // A command may outlive the tool that launched it. Only its start can
        // identify the launching interval, and overlapping intervals are ambiguous.
        intervals.sort_unstable();
        self.executions.sort_by_key(|entry| entry.2);
        let mut active = Vec::new();
        let mut pending = intervals.into_iter().peekable();
        for (id, key, start) in std::mem::take(&mut self.executions) {
            if let Some(calls) = self.calls.get(&key) {
                if let [call] = calls.as_slice() {
                    self.attach(id, *call, "Call ID");
                }
            } else if let Some(ms) = start.filter(|&ms| ms <= self.nodes[&id].time) {
                while let Some((_, stop, call)) = pending.next_if(|&(begin, _, _)| begin <= ms) {
                    active.push((stop, call));
                }
                active.retain(|&(stop, _)| stop >= ms);
                if let [(_, call)] = active.as_slice() {
                    self.attach(id, *call, "Inferred from start time");
                }
            }
        }
    }
}

fn tree<'a>(
    snapshot: &Snapshot,
    all: &'a Events,
    facts: &[&'a Fact],
    f: &Trace,
) -> Result<(Tree<'a>, Bucket)> {
    let session = &all.session;
    let known: HashSet<_> = facts.iter().map(|fact| own(fact)).collect::<Result<_>>()?;
    let scope = Scope {
        direction: f.direction.clone(),
        content: f.content.clone(),
        ..Default::default()
    };
    let bytes = Bytes::new(&scope);
    let (mut tree, mut stats) = (Tree::default(), Bucket::default());
    let mut add = |part: &Part| {
        Named::new(snapshot, None, part)?.add(&mut stats);
        Ok(())
    };
    let mut adder = Adder::new(&[]);
    for &fact in facts {
        let id = all.id(fact)?;
        let anchor = if known.contains(&fact.anchor) {
            let Anchor { day, seq } = fact.anchor;
            let session = session.id;
            EventId { day, session, seq }.pack()?
        } else {
            id
        };
        let mut counted = Counted::from(fact);
        let matches = bytes.as_ref().is_none_or(|bytes| bytes.matches(&counted));
        if !matches {
            counted.bytes = None;
        }
        tree.add(session.app, fact, id, anchor, matches);
        let profiles = fact.linked.as_slice();
        adder.push(session.id, fact.time, profiles, true, counted, &mut add)?;
    }
    adder.finish(&mut add)?;
    Ok((tree, stats))
}

fn own(fact: &Fact) -> Result<Anchor> {
    Ok(Anchor {
        day: ids::day(fact.time)?,
        seq: fact.seq,
    })
}

/// One turn of a session: its calls as a tree, or every row of it.
pub fn detail(paths: &Paths, f: &Trace) -> Result<Value> {
    let snapshot = f.snapshot(paths)?;
    let (mut result, shown) = turn(paths, &snapshot, f)?;
    snapshot.describe_events(paths, &mut result)?;
    if let Some(all) = shown {
        name_events(&all, &mut result)?;
    }
    report_lost(&snapshot, &mut result)?;
    Ok(result)
}

fn turn(paths: &Paths, snapshot: &Snapshot, f: &Trace) -> Result<(Value, Option<Events>)> {
    ensure!(
        !f.app.is_empty() && !f.thread.is_empty(),
        "Select a session"
    );
    let empty = || {
        let nothing = json!({"events":[],"nodes":[],"rows":[],"offset":0,"count":0});
        (nothing, None)
    };
    let Some(session) = find(snapshot, f)? else {
        return Ok(empty());
    };
    let all = snapshot.events(session, [i64::MIN, i64::MAX])?;
    let mut facts = visible(snapshot, &all, f)?;
    let anchor = f.anchor.in_books(paths)?.number(&all)?;
    let turns = turns(&all, &facts, f, anchor)?;
    let index = if anchor.is_some_and(|anchor| anchor >= 0) {
        turns
            .iter()
            .position(|t| t.selected && (f.turn.is_empty() || all.text(t.turn) == f.turn))
    } else if !f.turn.is_empty() {
        turns.iter().position(|t| all.text(t.turn) == f.turn)
    } else {
        turns
            .iter()
            .enumerate()
            .max_by_key(|(_, t)| t.last)
            .map(|(i, _)| i)
    };
    let Some(index) = index else {
        return Ok(empty());
    };
    let turn = &turns[index];
    let start = turn.first.max(f.start);
    let stop = turn.last.saturating_add(1).min(end(f));
    let key = all.text(turn.turn);
    facts.retain(|fact| fact.refs[TURN] == turn.turn && (start..stop).contains(&fact.time));
    let (mut tree, stats) = tree(snapshot, &all, &facts, f)?;
    let executions = tree.executions.len();
    tree.pair();
    let mut ids: Vec<_> = tree.nodes.keys().copied().collect();
    ids.sort_unstable_by_key(|&id| std::cmp::Reverse((tree.nodes[&id].time, id)));
    let source = if f.raw && f.app == "Codex" && f.window.is_empty() && !key.is_empty() {
        tree.terminal
            .and_then(|id| source::read(paths, snapshot, f, &all, tree.nodes[&id].fact).ok())
    } else {
        None
    };
    let mut rows = source
        .as_ref()
        .map(|s| s.rows.clone())
        .unwrap_or_else(|| ids.clone());
    if !f.raw {
        rows.retain(|&id| tree.nodes[&id].root == id && Some(id) != tree.terminal);
        rows.sort_by_key(|id| tree.nodes[id].number.is_none());
    }
    let count = rows.len();
    let size = if f.raw { 100 } else { 6 };
    let target = anchor.and_then(|anchor| {
        let node = tree.nodes.get(&anchor)?;
        Some(if f.raw { anchor } else { node.root })
    });
    let pos = rows
        .iter()
        .position(|&id| Some(id) == target)
        .unwrap_or(f.offset.max(0) as usize);
    let offset = pos.min(count.saturating_sub(1)) / size * size;
    let rows = &rows[offset..count.min(offset + size)];
    let roots: HashSet<_> = rows
        .iter()
        .filter_map(|id| tree.nodes.get(id).map(|n| n.root))
        .collect();
    let mut events = Vec::new();
    for id in ids {
        let n = &tree.nodes[&id];
        if roots.contains(&n.root) || Some(id) == tree.terminal || target == Some(id) {
            let mut data = json!(all.restore(snapshot, n.fact)?);
            data.as_object_mut().unwrap().remove("turn_start");
            data["id"] = json!(id);
            data["parent_id"] = json!(n.parent);
            data["link"] = json!(n.link);
            data["response_number"] = json!(n.number.map(|n| n + turn.preceding));
            data["incoming"] = json!(n.incoming);
            data["content"] = json!(n.content);
            data["counted"] = json!(n.counted);
            events.push(data);
        }
    }
    if let Some(source) = &source {
        for id in rows {
            if let Some(extra) = source.extra.get(id) {
                events.push(extra.value(*id, f, key));
            }
        }
    }
    let stats = stats.value();
    let sum = Usage {
        total: stats["tokens"].as_i64(),
        input: stats["input"].as_i64(),
        output: stats["output"].as_i64(),
        read: stats["cached"].as_i64(),
        write: stats["written"].as_i64(),
        reasoning: tree.reasoning,
        ..Usage::default()
    };
    // A live inspector can be browsing an old turn. The follow control belongs to the session now.
    let session = &all.session;
    let status = (f.states).status(session.app.label(), &session.thread, session.outcome);
    let running = f.end == 0 && status.state == "Working";
    let reply = json!({
        "running":running, "source":source.is_some(),
        "nodes":nodes(&events)?, "events":events, "rows":rows,"offset":offset,"count":count,
        "turn":key, "number":turn.number, "stats":stats, "breakdown":breakdown(&sum),
        "older":index.checked_sub(1).map(|i|turns[i].anchor),
        "newer":turns.get(index+1).map(|t|t.anchor),
        "partial":turn.first < start || turn.last >= stop,
        "executions":executions,"failures":tree.failures,
        "reasoning":tree.reasoning, "incomplete":tree.incomplete,
    });
    Ok((reply, Some(all)))
}
