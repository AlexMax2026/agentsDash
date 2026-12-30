//! Computer and backup controls also work on a machine with no listener.
use super::*;
use crate::{
    activity::index::Indexer,
    history::{backup, follow, store::meta},
};

pub(super) const AGAIN: &str = "Pair again";
pub(super) const REMOVED: &str = "removed";
/// Shown until this computer is paired again, with a new key.
#[derive(Serialize, Deserialize)]
pub(super) struct Dropped {
    pub key: Id,
    pub name: String,
    pub at: i64,
    pub successor: Option<String>,
}
impl Dropped {
    fn text(&self) -> String {
        match &self.successor {
            Some(name) => {
                format!("History continues on {name}. Pair again to resume sharing.")
            }
            None => format!("Removed on {}, {}", self.name, claim::date(self.at)),
        }
    }
}

/// With no listener. The paired computers are still listed, because a busy port
/// does not undo a pairing.
pub(super) fn idle(folder: &Folder, writer: &Queue, problem: Option<&str>) -> Result<Value> {
    let peers = match folder.local_snapshot()? {
        Some(local) if problem != Some(AGAIN) => local.peers()?,
        _ => vec![],
    };
    let mut state = json!({"peers":peers,"books":[],"problems":problems(writer)});
    if let Some(problem) = problem {
        state["problem"] = json!(problem);
    }
    statements(folder, state)
}

/// What keeps this computer from collecting or storing, as far as this run knows.
pub(crate) fn problems(writer: &Queue) -> Value {
    let state = writer.health.read();
    json!(Problem::of(&state, state.stopped, now()))
}
/// A page says that the history was damaged until the user has read it in Settings.
pub(super) async fn seen(writer: &Queue) -> Result<()> {
    let forget = "DELETE FROM meta WHERE key IN('salvaged','salvaged_rows','salvaged_back')";
    let forget = move |index: &mut Indexer| Ok(index.writer.db.execute(forget, [])?);
    writer.request(forget).await.map(drop)
}

pub(super) fn statements(folder: &Folder, mut state: Value) -> Result<Value> {
    let snapshot = folder.snapshot()?;
    let db = snapshot.as_ref().map(|s| &s.db);
    state["name"] = json!(match db {
        Some(db) => hostname(db)?,
        None => platform::hostname()?,
    });
    state["backup"] = backup::status(folder, db)?;
    state["questions"] = json!([]);
    if state["problem"].is_null()
        && let Some(local) = folder.local_snapshot()?
        && let Some(dropped) = local.get::<Dropped>(REMOVED)?
    {
        state["problem"] = json!(dropped.text());
    }
    if let Some(db) = db {
        let uid: Id = db.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
        state["own"] = json!(uid);

        // Null: nobody chose yet, and nothing is sent.
        state["liveWords"] = json!(choices::read(db, Choice::LiveWords, b"")?);
        if db.table_exists(None, "follow_state")?
            && let Some(peers) = state["peers"].as_array_mut()
        {
            let mut query=db.prepare_cached("SELECT coalesce(sum(length(r.body)),0),s.remaining FROM book b
                JOIN follow_state s ON b.id=s.book LEFT JOIN record r ON r.book=b.id WHERE b.uid=? AND b.role=3 GROUP BY b.id")?;
            for peer in peers {
                let book: Id = serde_json::from_value(peer["book"].clone())?;
                let mut rows = query.query([book])?;
                if let Some(r) = rows.next()? {
                    let received: i64 = r.get(0)?;
                    let left: i64 = r.get(1)?;
                    if left > 0 {
                        peer["progress"] =
                            json!({"received":received,"total":received.saturating_add(left)});
                    }
                }
                if peer["link"]["connected"] != true
                    && let Some(last) = peer["received"]
                        .as_i64()
                        .or_else(|| peer["paired"].as_i64())
                    && now().saturating_sub(last) > 120_000
                {
                    peer["problem"] = json!(
                        "No recent contact. Check that both apps are running and can reach each other."
                    );
                }
            }
        }
        if db.table_exists(None, "follow_compared")?
            && let Some(peers) = state["peers"].as_array_mut()
        {
            for peer in peers {
                let book: Id = serde_json::from_value(peer["book"].clone())?;
                peer["compared"] = json!(follow::state_db(db, book)?);
            }
        }
        // A damaged history file was set aside. The pages say what became of it.
        if let Some(at) = meta::int(db, "salvaged")? {
            state["salvaged"] = json!({"at":at,"kept":meta::int(db,"salvaged_rows")?,
                "returned":meta::int(db,"salvaged_back")?});
        }
        if claim::leaving(db)?
            && state["problem"].is_null()
            && state["peers"].as_array().is_none_or(Vec::is_empty)
        {
            state["problem"] = json!("Pair again to register a separate computer.");
        }
        state["questions"] = json!(questions(folder, db)?);
    }
    Ok(state)
}
fn questions(folder: &Folder, db: &rusqlite::Connection) -> Result<Vec<Value>> {
    let mut list = Vec::new();
    if let Some(count) = meta::int(db, "brake")?.filter(|v| *v > 0) {
        list.push(brake(count));
    }
    if let Some(claim) = Claim::read(db)? {
        list.extend(claim.question());
    } else if let Some(bound) = machine::bound(db)?
        && bound != machine::of(folder)?
    {
        list.push(json!({
            "id":"pair","title":AGAIN,
            "detail":"This history came from another computer. Pair again, and you are asked which one this is. To decide without another computer, choose here. Either choice makes a new connection key, keeps the history and ends the previous pairings. Only replace the original computer if it is no longer in use.",
            "actions":[{"id":"replace","label":"Replace the original computer"},
                {"id":"additional","label":"An additional computer"}]
        }));
    }
    if follow::copied(db)? {
        list.push(json!({
            "id":"copy","title":"Possible duplicate computer",
            "detail":"This history was taken back from another computer three times in a day. That happens when two copies of one computer are in use. Local collection continues without sharing history until you answer.",
            "actions":[{"id":"own","label":"Make it a computer of its own"}]
        }));
    }
    Ok(list)
}
pub(crate) fn brake(count: i64) -> Value {
    json!({"id":"brake","title":"Keep these events?",
        "detail":format!("agentsDash is about to remove {count} events."),
        "actions":[{"id":"keep","label":"Keep them"},{"id":"continue","label":"Go on"}]})
}
pub(super) async fn edit(
    writer: &Queue,
    choice: Choice,
    subject: Vec<u8>,
    value: Value,
) -> Result<()> {
    writer
        .request(move |index| {
            let tx = index.writer.db.transaction()?;
            choices::save(&tx, choice, &subject, value, now())?;
            tx.commit()?;
            Ok(())
        })
        .await
}
pub(super) async fn backup(folder: &Folder, writer: &Queue, data: Value) -> Result<()> {
    let folder = folder.clone();
    writer
        .request(move |index| {
            let input = || data["path"].as_str().context("Choose a backup location");
            match data["action"].as_str() {
                Some("folder") => backup::select(&folder, &index.writer.db, input()?)?,
                Some("take") => {
                    backup::take(&mut index.writer.db, input()?)?;
                    index.release()?;
                }
                Some("restore") => {
                    let time = data["time"].as_i64().context("Select a saved date")?;
                    index.writer.maintain_history(true)?;
                    backup::rewind(&folder, &mut index.writer.db, time)?;
                    index.release()?;
                }
                Some("save") => {
                    index.writer.maintain_history(true)?;
                    backup::save(&folder, &index.writer.db)?;
                    meta::set_int(&index.writer.db, "last_backup", now())?;
                }
                _ => bail!("Unknown backup command"),
            }
            Ok(())
        })
        .await
}
pub(super) async fn answer(writer: &Queue, data: Value) -> Result<()> {
    ensure!(data["id"] == "brake", "This question is no longer pending");
    let action = match data["action"].as_str() {
        Some("keep") => "keep",
        Some("continue") => "continue",
        _ => bail!("Unknown answer"),
    };
    writer
        .request(move |index| {
            let tx = index.writer.db.transaction()?;
            ensure!(
                meta::int(&tx, "brake")?.is_some_and(|n| n > 0),
                "This question is no longer pending"
            );
            let digest=meta::text(&tx,"brake_digest")?.context("No pending removals")?;
            tx.execute("DELETE FROM meta WHERE key IN ('brake','brake_digest','approved_removals','kept_removals')",[])?;
            meta::set_text(&tx,if action=="keep"{"kept_removals"}else{"approved_removals"},&digest)?;
            tx.commit()?;
            Ok(())
        })
        .await
}
