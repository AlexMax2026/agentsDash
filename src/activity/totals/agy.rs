//! What Antigravity counted in each conversation. Its database has a row for every request to a model,
//! beside the transcript that the store is made of.
use super::{Compared, SETTLED, changed, lacks};
use crate::{
    activity::{
        adapters::App,
        index::{AgyRequest, agy_answered, agy_step},
    },
    history::store::{REQUEST, read::Snapshot},
    infra::paths::Paths,
};
use anyhow::Result;
use std::{collections::HashMap, fs};

pub(super) fn compare(paths: &Paths, snapshot: &Snapshot, now: i64) -> Result<Option<Compared>> {
    let mut result: Option<Compared> = None;
    for root in paths.roots(App::Agy) {
        let Some(folder) = root.parent().map(|data| data.join("conversations")) else {
            continue;
        };
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let database = entry.path();
            let name = database.file_stem().and_then(|name| name.to_str());
            if database.extension().is_none_or(|x| x != "db") || !paths.plain(&database) {
                continue;
            }
            // Its last change can still be in the write-ahead log.
            let last = changed(&database).max(changed(&database.with_extension("db-wal")));
            let age = now - last.unwrap_or(0);
            let (Some(name), Some(requests)) = (name, agy_answered(&database, 0)) else {
                continue;
            };
            let result = result.get_or_insert_default();
            let counted = requests.values().map(|request| request.total()).sum();
            if counted == 0 || age < SETTLED {
                continue;
            }
            let stored = stored(snapshot, name, requests)?;
            if stored == 0 && !root.join(name).exists() {
                result.unlogged(counted, stored, age);
            } else {
                result.add(counted, stored, lacks(counted, stored));
            }
        }
    }
    Ok(result)
}

/// The tokens of the requests that the store has as responses of the conversation. After an edit the
/// transcript has more than the database, so the sums do not tell.
fn stored(
    snapshot: &Snapshot,
    conversation: &str,
    mut requests: HashMap<u64, AgyRequest>,
) -> Result<i64> {
    let mut tokens = 0;
    if let Some(session) = snapshot.find(App::Agy, conversation)? {
        let events = snapshot.events(session, [i64::MIN, i64::MAX])?;
        for fact in &events.facts {
            if let Some(usage) = &fact.usage
                && let Some(step) = agy_step(events.text(fact.refs[REQUEST]))
                && requests.get(&step).is_some_and(|request| request.is(usage))
                && let Some(request) = requests.remove(&step)
            {
                tokens += request.total();
            }
        }
    }
    Ok(tokens)
}
