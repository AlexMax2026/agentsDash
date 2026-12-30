//! Exposes the history through the Snapshot contract of the reports.
//! Queries keep the main database read-only. Only hot sessions need a private
//! in-memory overlay. The two block columns are projected independently.
mod combined;
pub(crate) mod observations;
use super::{
    Folder, derive,
    facts::{
        self, Damaged, damage,
        events::{self, Codec},
    },
};
use crate::history::store::{
    self,
    codec::{Packer, Role, Seal},
    ids::EventId,
    segment::core_tag,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{
    Connection,
    functions::{Context as Arguments, FunctionFlags},
    params,
};
use std::path::Path;

fn project(ctx: &Arguments<'_>, refs: bool, codec: &mut Codec) -> Result<Vec<u8>> {
    let packed = ctx.get(0)?;
    let number: i64 = ctx.get(1)?;
    ensure!(ctx.get::<i64>(2)? == number, "Stale derived block");
    let body = ctx.get_raw(6).as_blob()?;
    let row = facts::Row {
        kind: facts::Kind::Events as i64,
        key: ctx.get_raw(3).as_blob()?,
        month: ctx.get(4)?,
        format: ctx.get(5)?,
        body: Some(body),
    };
    ensure!(row.format == 1, "Expected a full block");
    row.verify(&ctx.get(9)?, ctx.get(7)?, number, ctx.get(8)?)?;
    let (a, b) = events::parts(body)?;
    // A projected value goes straight to the in-process reader. Keep the
    // seal, but do not copy or recompress individual columns.
    let mut projected = vec![0];
    projected.extend(Seal::space());
    let role = if refs {
        projected.extend_from_slice(&codec.unpack(b)?);
        Role::Refs
    } else {
        use core_tag::*;
        let data = codec.unpack(a)?;
        let mut core = events::borrowed(&data)?;
        core.retain(|(tag, _)| {
            !matches!(
                *tag,
                LABEL | SOURCE_TYPE | EVIDENCE | OWN | FILE | TURN_START | 30..=35
            )
        });
        let derived = codec.unpack(ctx.get_raw(10).as_blob()?)?;
        core.extend(events::borrowed(&derived)?);
        // Aggregate scans never inspect local evidence. Keep it out of
        // SQLite's argument list and avoid decompressing it in that case.
        let local;
        if let Some(place_bytes) = ctx.get_raw(11).as_blob_or_null()? {
            local = codec.unpack(place_bytes)?;
            let mut place = events::borrowed(&local)?;
            place.retain(|(tag, _)| matches!(*tag, FILE | POS | LINE));
            core.extend(place);
        }
        events::append(&mut projected, &core);
        Role::Core
    };
    Seal { role, id: packed }.close(&mut projected[1..]);
    Ok(projected)
}
struct Scope {
    /// Their numbers, 1 for this computer.
    books: Vec<i64>,
    /// How the mixed sessions are linked: 0 over all books, or the number of the only one that is
    /// selected. None while there is no mixed session.
    variant: Option<i64>,
}
impl Scope {
    fn own(&self) -> bool {
        self.books.contains(&1)
    }
    fn list(&self) -> String {
        join(self.books.iter())
    }
    fn copies(&self) -> String {
        join(self.books.iter().filter(|book| **book != 1))
    }
    /// Leaves the mixed sessions to their own tables.
    fn plain(&self, session: &str) -> String {
        match self.variant {
            Some(_) => format!("AND {session} NOT IN (SELECT session FROM main.mixed)"),
            None => String::new(),
        }
    }
}
fn join<'a>(books: impl Iterator<Item = &'a i64>) -> String {
    books.map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// Shows this computer alone. True when the caller has to fill in what is still pending.
pub(crate) fn install(db: &Connection) -> Result<bool> {
    let scope = Scope {
        books: vec![1],
        variant: None,
    };
    install_for(db, &scope, false)
}
/// The same for the writer. Its views have to show what it appends later, which is in the previews
/// as soon as it is pending.
pub(crate) fn install_live(db: &Connection) -> Result<()> {
    let scope = Scope {
        books: vec![1],
        variant: None,
    };
    install_for(db, &scope, true).map(drop)
}

fn install_for(db: &Connection, scope: &Scope, live: bool) -> Result<bool> {
    for (name, refs) in [("history_core", false), ("history_refs", true)] {
        let buffers = std::sync::Mutex::new(Codec::new()?);
        let notes = damage::notes(db);
        db.create_scalar_function(
            name,
            12,
            FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_UTF8,
            move |args| {
                let codec = &mut *buffers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                // The reader of the block counts its events as lost, and the page goes on.
                let block = project(args, refs, codec);
                if let (Err(_), Some(notes), Ok(EventId { session, .. })) =
                    (&block, &notes, EventId::unpack(args.get(0)?))
                {
                    damage::leave(notes, Damaged::Session(session));
                }
                Ok(block.unwrap_or_default())
            },
        )?;
    }
    let pending = live
        || scope.own()
            && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM pending WHERE book=1)",
                [],
                |r| r.get(0),
            )?;
    // The UNION must contain addresses only. An ORDER BY ... LIMIT on a union with
    // scalar expressions evaluates those expressions for every preceding block.
    let args = "b.packed,b.number,r.number,r.key,r.month,r.format,r.body,r.life,r.hash,o.uid";
    let lookup = "FROM main.record r JOIN main.book o ON o.id=r.book";
    // Where an event is in a log never leaves its computer.
    let local = match scope.copies().as_str() {
        "" => "JOIN main.place p ON p.id=r.id",
        _ => "LEFT JOIN main.place p ON p.id=r.id",
    };
    let books = match &scope.books[..] {
        [one] => format!("={one}"),
        _ => format!(" IN ({})", scope.list()),
    };
    if !pending && scope.variant.is_none() {
        db.execute_batch(&format!(
            "CREATE TEMP VIEW segment AS
            SELECT b.packed AS id,b.t0,b.t1,b.n,
                 coalesce((SELECT history_core({args},b.data,p.data) {lookup} {local} WHERE r.id=b.id),x'') AS core,
                 coalesce((SELECT history_refs({args},NULL,NULL) {lookup} WHERE r.id=b.id),x'') AS refs,
                 coalesce((SELECT history_core({args},b.data,NULL) {lookup} WHERE r.id=b.id),x'') AS scan
            FROM main.block b WHERE b.book{books};
            CREATE TEMP VIEW rollup AS SELECT packed AS id,data FROM main.sum WHERE book{books};"
        ))?;
        return Ok(false);
    }
    // The union needs matching INTEGER affinity for rid. An untyped
    // NULL makes SQLite sort the preceding blocks for every event ID.
    let none = "CAST(NULL AS INTEGER)";
    let plain = scope.plain("session");
    // Pending rows replace those of this computer. A copy can have a row at the same address when
    // they withdraw the last event of the session here.
    let replaced = |current: &str| match scope.copies().as_str() {
        "" => format!("AND {current}"),
        _ => format!("AND (book<>1 OR {current})"),
    };
    let mut skip = [String::new(), String::new()];
    let mut addresses = Vec::new();
    let mut sums = Vec::new();
    let mut late = false;
    if pending {
        late = !live && !ready(db)?;
        if late {
            db.execute_batch(
                "CREATE TEMP TABLE hot(sid INTEGER PRIMARY KEY);
                CREATE TEMP TABLE fresh(id INTEGER PRIMARY KEY,t0,t1,n,core,refs);
                CREATE TEMP TABLE recent(id INTEGER PRIMARY KEY,data);",
            )?;
            skip = ["session NOT IN (SELECT sid FROM hot)"; 2].map(replaced);
        } else {
            db.execute_batch("CREATE TEMP VIEW fresh AS SELECT id,t0,t1,n,core,refs FROM main.preview_event WHERE n>0;
                CREATE TEMP VIEW recent AS SELECT id,data FROM main.preview_sum WHERE data IS NOT NULL;")?;
            skip = [
                "packed NOT IN (SELECT id FROM preview_event)",
                "packed NOT IN (SELECT id FROM preview_sum)",
            ]
            .map(replaced);
        }
        let plain = scope.plain("(id>>23&16777215)");
        addresses.push(format!(
            "SELECT id,t0,t1,n,{none},{none} FROM fresh WHERE 1 {plain}"
        ));
        sums.push(format!("SELECT id,data FROM recent WHERE 1 {plain}"));
    }
    if let Some(variant) = scope.variant {
        let kept = format!("variant={variant} AND stamp IN (SELECT stamp FROM main.mixed)");
        addresses.push(format!(
            "SELECT id,t0,t1,n,{none},number FROM main.mixed_block WHERE {kept}"
        ));
        sums.push(format!("SELECT id,data FROM main.mixed_sum WHERE {kept}"));
    }
    let column = |stored: &str, name: &str| {
        let fresh = if pending {
            format!("(SELECT {name} FROM fresh WHERE id=a.id)")
        } else {
            "NULL".into()
        };
        let mixed = match scope.variant {
            Some(_) => format!(
                "WHEN a.mid IS NOT NULL THEN (SELECT {name} FROM main.mixed_block WHERE number=a.mid)"
            ),
            None => String::new(),
        };
        format!(
            "CASE WHEN a.rid IS NOT NULL THEN coalesce(({stored} WHERE b.id=a.rid),x'') {mixed} ELSE {fresh} END"
        )
    };
    let block = "JOIN main.block b ON b.id=r.id";
    let core = column(
        &format!("SELECT history_core({args},b.data,p.data) {lookup} {local} {block}"),
        "core",
    );
    let refs = column(
        &format!("SELECT history_refs({args},NULL,NULL) {lookup} {block}"),
        "refs",
    );
    let scan = column(
        &format!("SELECT history_core({args},b.data,NULL) {lookup} {block}"),
        "core",
    );
    let [skip_blocks, skip_sums] = skip;
    db.execute_batch(&format!(
        "CREATE TEMP VIEW addresses AS
            SELECT packed AS id,t0,t1,n,id AS rid,{none} AS mid FROM main.block
                WHERE book{books} {skip_blocks} {plain}
            UNION ALL {};
        CREATE TEMP VIEW segment AS SELECT a.id,a.t0,a.t1,a.n,
            {core} AS core,{refs} AS refs,{scan} AS scan FROM addresses a;
        CREATE TEMP VIEW rollup AS
            SELECT packed AS id,data FROM main.sum WHERE book{books} {skip_sums} {plain}
            UNION ALL {};",
        addresses.join(" UNION ALL "),
        sums.join(" UNION ALL ")
    ))?;
    Ok(late)
}

// A journal from a previous build may have no projected rows. In that
// case reconstruct the entire overlay for that snapshot, never a partial one.
fn ready(db: &Connection) -> Result<bool> {
    if !db.table_exists(None, "previewed")? {
        return Ok(false);
    }
    let mut stmt = db.prepare(
        "SELECT p.id,p.session,p.day,p.start,p.payload,p.hash,c.hash FROM pending p
        LEFT JOIN previewed c ON c.number=p.id WHERE p.book=1",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let saved: [u8; 16] = r.get(5)?;
        if r.get::<_, Option<[u8; 16]>>(6)? != Some(saved) {
            return Ok(false);
        }
        let data = r.get_ref(4)?.as_blob()?;
        if saved != super::write::digest(r.get(1)?, r.get(2)?, r.get(3)?, r.get(0)?, data) {
            // The previews were made from it when it was good, and have checksums of their own.
            damage::note(db, Damaged::Session(r.get(1)?));
        }
    }
    Ok(true)
}

// A wide read holds several independent SQLite transactions. Workers may
// reuse only the leader's in-memory rows for the same committed state.
// Folding advances the boundary without changing the report revision.
fn reuse(db: &Connection, leader: &Connection) -> Result<bool> {
    let stamp = |conn: &Connection| {
        conn.query_row(
            "SELECT uid,life,head,
                (SELECT value FROM meta WHERE key='generation'),
                (SELECT value FROM meta WHERE key='revision'),
                (SELECT value FROM meta WHERE key='folded')
             FROM book WHERE id=1 AND EXISTS(SELECT 1 FROM pending WHERE book=1)",
            [],
            |r| {
                Ok((
                    r.get::<_, [u8; 16]>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )
        .optional()
    };
    use rusqlite::OptionalExtension;
    if !leader.table_exists(Some("temp"), "hot")? {
        return Ok(false);
    }
    let Some(before) = stamp(leader)? else {
        return Ok(false);
    };
    if stamp(db)? != Some(before) {
        return Ok(false);
    }
    for (select, insert) in [
        ("SELECT sid FROM temp.hot", "INSERT INTO temp.hot VALUES(?)"),
        (
            "SELECT id,t0,t1,n,core,refs FROM temp.fresh",
            "INSERT INTO temp.fresh VALUES(?,?,?,?,?,?)",
        ),
        (
            "SELECT id,data FROM temp.recent",
            "INSERT INTO temp.recent VALUES(?,?)",
        ),
    ] {
        let mut get = leader.prepare(select)?;
        let n = get.column_count();
        let mut put = db.prepare(insert)?;
        let mut rows = get.query([])?;
        while let Some(row) = rows.next()? {
            let values = (0..n)
                .map(|i| row.get_ref(i).map(rusqlite::types::ToSqlOutput::Borrowed))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            put.execute(rusqlite::params_from_iter(values))?;
        }
    }
    Ok(true)
}

fn overlay(db: &Connection) -> Result<()> {
    let mut codec = Codec::new()?;
    let mut packer = Packer::new()?;
    let mut sessions =
        db.prepare("SELECT DISTINCT session FROM pending WHERE book=1 ORDER BY session")?;
    let mut rows = sessions.query([])?;
    while let Some(row) = rows.next()? {
        let sid = row.get(0)?;
        let s = derive::session::header(db, sid)?;
        let mut view = match derive::session::load(db, s, &mut codec) {
            Ok(loaded) => loaded.view,
            Err(error) => {
                // Its folded blocks are shown, and those that are damaged count as lost.
                let what = damage::found(&error).ok_or(error)?;
                damage::note(db, what);
                continue;
            }
        };
        db.execute("INSERT INTO hot VALUES(?)", [sid])?;
        let days = view
            .facts()
            .iter()
            .map(|f| store::ids::day(f.time))
            .collect::<Result<std::collections::BTreeSet<_>>>()?;
        view.touch_all(days.iter().copied(), Default::default(), None);
        for day in days {
            for seq in view.cut(day) {
                let id = EventId {
                    day,
                    session: sid,
                    seq,
                };
                let part = view.members(day, seq);
                if part.is_empty() {
                    continue;
                }
                let packed =
                    store::segment::encode(&mut packer, &view.session, id, &part, &view.ids)?;
                db.execute(
                    "INSERT INTO fresh VALUES(?,?,?,?,?,?)",
                    params![
                        id.pack()?,
                        part[0].time,
                        part.last().unwrap().time,
                        part.len() as i64,
                        packed.core,
                        packed.refs
                    ],
                )?;
            }
            let id = EventId {
                day,
                session: sid,
                seq: 0,
            };
            db.execute(
                "INSERT INTO recent VALUES(?,?)",
                params![
                    id.pack()?,
                    store::rollup::encode(id, &store::rollup::compute(view.day(day)))?
                ],
            )?;
        }
    }
    Ok(())
}

pub(crate) fn open(path: &Path, leader: Option<&Connection>) -> Result<Option<Connection>> {
    let folder = Folder::new(path.parent().context("No history directory")?)?;
    ensure!(Folder::is_history(path), "Unexpected history path");
    let Some(snapshot) = folder.snapshot()? else {
        return Ok(None);
    };
    let db = snapshot.db;
    ensure!(
        db.is_readonly(rusqlite::MAIN_DB)?,
        "History reader must not be writable"
    );
    // query_only covers TEMP as well. The main handle is SQLITE_OPEN_READ_ONLY throughout.
    db.execute_batch("PRAGMA query_only=OFF;PRAGMA temp_store=MEMORY")?;
    if install(&db)?
        && !leader
            .map(|main| reuse(&db, main))
            .transpose()?
            .unwrap_or(false)
    {
        overlay(&db)?;
    }
    db.execute_batch("PRAGMA query_only=ON")?;
    Ok(Some(db))
}
/// What `open` shows of a computer that has not collected anything.
pub(crate) fn empty() -> Result<Connection> {
    let db = super::folder::empty()?;
    install(&db)?;
    Ok(db)
}
impl Folder {
    pub fn reports(&self) -> Result<store::read::Snapshot> {
        store::read::Snapshot::open(&self.path())
    }
}
