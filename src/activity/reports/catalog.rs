//! The values of the filter menus.
use super::{App, Snapshot};
use crate::{history::store::Profile, infra::paths::Paths};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Every combination of app, project, model and window that an event carries itself. A profile
/// without `first` only comes from the link between events and responses, or lost all its events.
pub fn catalog(paths: &Paths) -> Result<Value> {
    let snapshot = Snapshot::for_page(paths, "")?;
    let mut all = BTreeSet::new();
    let mut add = |profile: &Profile| -> Result<()> {
        let app = App::from_number(profile.app).context("Unknown app")?;
        all.insert((
            app.label(),
            snapshot.name(profile.project)?,
            snapshot.name(profile.model)?,
            snapshot.name(profile.window)?,
        ));
        Ok(())
    };
    snapshot.each_first(|id, _| add(&snapshot.profile(id)?))?;
    let rows = all.into_iter().map(|(app, project, model, window)| {
        json!({"app":app,"project":&*project,"model":&*model,"window":&*window})
    });
    Ok(Value::Array(rows.collect()))
}
