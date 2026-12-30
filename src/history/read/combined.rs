//! This computer and complete copies of others as one history, read-only.
//!
//! ```text
//! block, sum      of the selected books  ┐
//! pending rows    of this computer       ├─> segment, rollup, session, profile
//! mixed_*         of the selected books  ┘
//! ```
//!
//! Every row was derived when its records came, so a question costs what it costs over one
//! book. An event has the same number whichever books are selected. A session without a part
//! in another book also has the number that the reader of its own computer gives it.
use super::{Scope, install_for, overlay, reuse};
use crate::{
    history::store::read::{Books, Snapshot},
    history::{History, derive::books},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, config::DbConfig};

type Book = [u8; 16];

impl History {
    pub fn combined(&mut self) -> Result<Snapshot> {
        self.combined_for(None)
    }

    /// Like that of a snapshot, after the derived tables of every complete copy are finished.
    pub fn combined_for(&mut self, selected: Option<&[Book]>) -> Result<Snapshot> {
        books::settle(&self.db)?;
        self.folder()
            .snapshot()?
            .context("Missing history")?
            .combined_for(selected)
    }
}

impl crate::history::Snapshot {
    /// All books that count, or the selected ones among them. Which copy of an event counts
    /// depends on all of them either way, but one book alone links only its own events. No
    /// page offers some of several books, and a session that they share has no rows for that.
    pub fn combined_for(self, selected: Option<&[Book]>) -> Result<Snapshot> {
        open(self.db, selected, None)
    }

    /// The same as another snapshot, for a second thread.
    pub(crate) fn combined_beside(
        self,
        selected: Option<&[Book]>,
        leader: Option<&Connection>,
    ) -> Result<Snapshot> {
        open(self.db, selected, leader)
    }
}

fn open(
    db: Connection,
    selected: Option<&[Book]>,
    leader: Option<&Connection>,
) -> Result<Snapshot> {
    ensure!(
        db.is_readonly(rusqlite::MAIN_DB)?,
        "Expected a read-only snapshot"
    );
    let mut chosen = books::counted(&db)?;
    let all = chosen.len();
    chosen.retain(|book| selected.is_none_or(|selected| selected.contains(&book.uid)));
    let mixed = books::mixed(&db)?.filter(|_| !chosen.is_empty());
    let variant = match (&chosen[..], mixed) {
        (_, None) => None,
        ([one], _) if all > 1 => Some(one.id),
        (chosen, _) => {
            ensure!(chosen.len() == all, "Select one computer or all of them");
            Some(0)
        }
    };
    let scope = Scope {
        books: chosen.iter().map(|book| book.id).collect(),
        variant,
    };
    // Without this SQLite plans a lookup in one of these views again for every number it gets.
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
    db.execute_batch("PRAGMA query_only=OFF;PRAGMA temp_store=MEMORY")?;
    let late = install_for(&db, &scope, false)?;
    if late
        && !leader
            .map(|main| reuse(&db, main))
            .transpose()?
            .unwrap_or(false)
    {
        overlay(&db)?;
    }
    describe(&db, &scope)?;
    db.execute_batch("PRAGMA query_only=ON")?;
    Snapshot::of_books(db, Books::new(chosen, mixed))
}

/// Sessions and profiles as the selected books know them. The reader looks for both by these
/// names, and a temporary view comes before a table.
fn describe(db: &Connection, scope: &Scope) -> Result<()> {
    let copies = scope.copies();
    let plain = scope.plain("s.id");
    // The columns of `part` and `first` have no type. The plus takes that of the other side away,
    // or the comparison would convert each of their values and read all of them for each row.
    let mut sessions = vec![format!(
        "SELECT s.id,s.app,s.thread,a.parent,a.title,a.branch,a.folder,a.size,
           p.first,p.last,p.outcome,a.next
         FROM main.about a JOIN main.session s ON s.id=a.session
         JOIN main.part p ON p.session=+a.session AND p.book=+a.book
         WHERE a.book IN ({copies}) {plain}"
    )];
    if copies.is_empty() {
        sessions.clear();
    }
    if scope.own() {
        sessions.push(format!(
            "SELECT s.id,s.app,s.thread,s.parent,s.title,s.branch,s.folder,s.size,
               s.first,s.last,s.outcome,s.next
             FROM main.session s WHERE s.next>0 {plain}"
        ));
    }
    if let Some(variant) = scope.variant {
        // The names of a session are those of the book with its latest event.
        let named = ["parent", "title", "branch", "folder", "size"]
            .map(|name| format!("CASE v.owner WHEN 1 THEN s.{name} ELSE a.{name} END"))
            .join(",");
        sessions.push(format!(
            "SELECT s.id,s.app,s.thread,{named},v.first,v.last,v.outcome,v.next
             FROM main.mixed m JOIN main.session s ON s.id=m.session
             JOIN main.mixed_session v ON v.stamp=m.stamp AND v.variant={variant}
             LEFT JOIN main.about a ON a.book=v.owner AND a.session=s.id"
        ));
    }
    if sessions.is_empty() {
        sessions.push("SELECT * FROM main.session WHERE 0".into());
    }
    let first = match (scope.own(), copies.is_empty()) {
        (true, true) => "p.first".into(),
        (own, _) => {
            let copied = format!(
                "(SELECT min(f.time) FROM main.first f WHERE f.profile=+p.id AND f.book IN ({copies}))"
            );
            if own {
                format!("min(ifnull(p.first,{copied}),ifnull({copied},p.first))")
            } else {
                copied
            }
        }
    };
    db.execute_batch(&format!(
        "CREATE TEMP VIEW session(id,app,thread,parent,title,branch,folder,size,
           first,last,outcome,next) AS {};
         CREATE TEMP VIEW profile AS SELECT p.id,p.app,p.project,p.model,p.effort,p.requested,
           p.returned,p.observed,p.version,p.provider,p.fingerprint,p.window,{first} AS first
         FROM main.profile p;",
        sessions.join(" UNION ALL ")
    ))?;
    Ok(())
}
