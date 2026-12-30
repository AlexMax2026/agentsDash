use super::{Gate, SCAN, Sample, Saved, Store, Worker, os, processes};
use anyhow::{Context, Result, ensure};
use std::collections::{HashMap, HashSet};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    id: String,
    address: String,
    port: u16,
}

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Processes,
    Ports(Option<&'a [Binding]>),
    Automatic(&'a Worker),
}

// Keep the unpinned verdict on disk. A failed final scan must not leave an
// old quiet interval or an actionable result for a target that resumed work.
fn invalidate(store: &Store, ids: &HashSet<&str>) -> Result<()> {
    let mut snapshot = Sample::read(store)?;
    for id in ids {
        if let Some(observation) = snapshot.observations.get_mut(*id) {
            observation.invalidate();
        }
    }
    let report = &mut snapshot.report;
    for row in report.rows.iter_mut().chain(&mut report.ports) {
        if ids.contains(row.id.as_str()) && row.kind == "ready" {
            row.kind = "review".into();
            row.reason = "Activity could not be confirmed. Scan again.".into();
            row.idle = None;
        }
    }
    store.write(SCAN, &snapshot)
}

pub(super) fn cleanup(
    store: &Store,
    sample: &Sample,
    ids: &[String],
    source: Source<'_>,
) -> Result<String> {
    let ports = matches!(source, Source::Ports(_));
    let rows = if ports {
        &sample.report.ports
    } else {
        &sample.report.rows
    };
    let by_id: HashMap<_, _> = rows.iter().map(|row| (row.id.as_str(), row)).collect();
    let mut expected = HashMap::<&str, HashSet<(&str, u16)>>::new();
    if let Source::Ports(bindings) = source {
        if let Some(bindings) = bindings {
            for b in bindings {
                expected
                    .entry(&b.id)
                    .or_default()
                    .insert((&b.address, b.port));
            }
        } else {
            for row in rows {
                if let Some(port) = row.port {
                    expected
                        .entry(&row.id)
                        .or_default()
                        .insert((&row.address, port));
                }
            }
        }
    }
    let mut confirmed = 0;
    let mut failed = Vec::new();
    let mut uncertain = HashSet::new();
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        let Some(&row) = by_id.get(id.as_str()) else {
            continue;
        };
        if row.kind != "ready" || row.personal {
            continue;
        }
        if let Source::Automatic(worker) = source
            && (!worker.unattended() || !Saved::read(store)?.prefs.matches(row))
        {
            break;
        }
        let verified = (|| -> Result<()> {
            let old = sample
                .observations
                .get(id)
                .context("Missing process identity")?;
            let bindings = expected.get(id.as_str());
            ensure!(!ports || bindings.is_some(), "Missing reviewed listeners");
            let current = processes::revalidate(row, old, bindings)?;
            // A user pin and final stop are mutually exclusive, but neither
            // holds up sleep control or preference writes during the OS call.
            let action = store.try_lock(Gate::Action);
            let _action = action.context("Protection is changing. Try again.")?;
            let live = Saved::read(store)?;
            ensure!(!live.protected.contains(id), "Protected by you");
            if let Source::Automatic(worker) = source {
                ensure!(
                    worker.unattended() && live.prefs.matches(&current),
                    "Activity or settings changed"
                );
            }
            os::stop(&current)
        })();
        match verified {
            Ok(()) => confirmed += 1,
            Err(e) => {
                uncertain.insert(id.as_str());
                if failed.len() < 3 {
                    failed.push(format!("{}: {e}", row.name));
                }
            }
        }
    }
    if !uncertain.is_empty() {
        invalidate(store, &uncertain)?;
    }
    let count = ids.iter().collect::<HashSet<_>>().len();
    let mut text = format!(
        "Stopped {confirmed} of {count} selected. {} skipped.",
        count - confirmed
    );
    for failure in failed {
        text.push_str(&format!(" {failure}"));
    }
    let _lock = store.lock(Gate::State);
    let mut saved = Saved::read(store)?;
    saved.record(
        match source {
            Source::Processes => "Process cleanup",
            Source::Ports(_) => "Stop listeners",
            Source::Automatic(_) => "Automatic cleanup",
        },
        &text,
    );
    saved.store(store)?;
    Ok(text)
}
