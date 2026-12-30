//! Presentation IDs belong to a particular selection. Only the separately
//! resolved local address can be used to read a log or a saved gateway body.
use super::{Reach, Snapshot};
use crate::{activity::adapters::APPS, infra::paths::Paths};
use anyhow::{Context, Result};
use rusqlite::params;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Book = [u8; 16];
pub(crate) struct Labels(BTreeMap<Book, Value>);
impl Labels {
    pub(crate) fn new(view: &Snapshot, reach: &Reach) -> Result<Self> {
        let mut entries = BTreeMap::new();
        for computer in &reach.computers {
            let uid = u128::from_str_radix(&computer.id, 16)?.to_be_bytes();
            entries.insert(uid,json!({"id":computer.id,"name":computer.name,"here":computer.here,"updated":computer.updated}));
        }
        if entries.is_empty() {
            let uid: Book = view
                .db
                .query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
            let name = crate::history::local::hostname(&view.db)?;
            entries.insert(
                uid,
                json!({"id":format!("{:032x}",u128::from_be_bytes(uid)),"name":name,"here":true}),
            );
        }
        Ok(Self(entries))
    }
    pub(crate) fn own(&self) -> Result<&Value> {
        self.0
            .values()
            .find(|v| v["here"] == true)
            .context("Local history changed during read")
    }
    pub(crate) fn label(&self, uid: Book) -> Result<&Value> {
        self.0.get(&uid).context("History changed during read")
    }
}

impl Snapshot {
    pub(crate) fn describe_events(&self, paths: &Paths, reply: &mut Value) -> Result<()> {
        let labels = Labels::new(self, &Reach::new(paths, "")?)?;
        for event in reply["events"].as_array_mut().into_iter().flatten() {
            let Some(id) = event["id"].as_i64() else {
                continue;
            };
            let (label, local) = if self.books.is_some() {
                let Some((uid, local)) = self.origin(id)? else {
                    continue;
                };
                (labels.label(uid)?, local)
            } else {
                (labels.own()?, Some(id))
            };
            event["origin"] = label.clone();
            if label["here"] == true
                && let Some(number) = local
            {
                event["localEvent"] = json!(number);
            }
        }
        Ok(())
    }

    /// `named` is the app and the thread of a detail, whose file size the reply gets.
    pub(crate) fn describe_sessions(
        &self,
        reach: &Reach,
        reply: &mut Value,
        named: Option<(&str, &str)>,
    ) -> Result<()> {
        let labels = Labels::new(self, reach)?;
        let mut detail = None;
        for row in reply["threads"].as_array_mut().into_iter().flatten() {
            let app = APPS.into_iter().find(|a| row["app"] == a.label());
            let app = app.context("Session without an agent")?;
            let thread = row["thread"].as_str().context("Session without an ID")?;
            // Only subagents name a session whose own log is gone. Nothing tells where it was.
            let Some(id) = self.find(app, thread)? else {
                row["origins"] = json!([]);
                continue;
            };
            let title = self.stored_title(app, thread)?;
            let mut owners = vec![];
            if self.books.is_some() {
                for uid in self.origins(id)? {
                    owners.push(labels.label(uid)?.clone());
                }
            } else {
                owners.push(labels.own()?.clone());
            }
            if named == Some((app.label(), thread)) && reply_needs_size(&owners) {
                detail = Some((id, owners[0]["updated"].clone()));
            }
            row["origins"] = Value::Array(owners);
            if let Some(title) = title {
                row["title"] = json!(title);
            }
        }
        if let Some((id, updated)) = detail
            && reply.get("modelUsage").is_some()
        {
            let size: Option<i64> =
                self.db
                    .query_row("SELECT size FROM session WHERE id=?", params![id], |r| {
                        r.get(0)
                    })?;
            if let Some(size) = size {
                reply["sessionInfo"] = json!({"fileBytes":size,"asOf":updated});
            }
        }
        Ok(())
    }
}

fn reply_needs_size(owners: &[Value]) -> bool {
    owners.first().is_some_and(|item| item["here"] == false)
}
