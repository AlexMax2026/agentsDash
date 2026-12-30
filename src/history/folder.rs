//! The only owner of history paths, connection flags and file publication.
use crate::infra::platform;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, config::DbConfig, params};
use std::{
    fs::{self, File, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const APPLICATION: i64 = 0x61674833;
const VERSION: i64 = 1;

#[derive(Clone, Debug)]
pub struct Folder(PathBuf);

/// The right to write in this folder, which one process has. It ends with the last clone.
#[derive(Clone)]
pub struct Lease {
    _held: Arc<Held>,
}
// Unlock explicitly before closing. During a concurrent process launch
// another descriptor can refer to this open file until the child execs.
struct Held(File);
impl Drop for Held {
    fn drop(&mut self) {
        if let Err(error) = self.0.unlock() {
            eprintln!("Could not give up the data folder: {error}");
        }
    }
}

pub struct History {
    pub(crate) db: Connection,
    pub(crate) folder: Folder,
    pub(crate) _lease: Lease,
}

pub struct Snapshot {
    pub(crate) db: Connection,
}

fn regular(file: &Path) -> Result<bool> {
    match fs::symlink_metadata(file) {
        Ok(m) => {
            ensure!(
                m.is_file() && !platform::linked(&m),
                "Unexpected history file type"
            );
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn sidecars(file: &Path) -> [PathBuf; 3] {
    ["-wal", "-shm", "-journal"].map(|suffix| {
        let mut s = file.as_os_str().to_owned();
        s.push(suffix);
        s.into()
    })
}

fn cleanup(file: &Path) -> Result<()> {
    for p in sidecars(file).iter().map(PathBuf::as_path).chain([file]) {
        if regular(p)? {
            fs::remove_file(p)?;
        }
    }
    Ok(())
}

fn open(file: &Path, write: bool, create: bool) -> Result<Connection> {
    let mut flags = OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    if write {
        flags |= OpenFlags::SQLITE_OPEN_READ_WRITE;
    } else {
        flags |= OpenFlags::SQLITE_OPEN_READ_ONLY;
    }
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    for path in sidecars(file) {
        regular(&path)?;
    }
    let db = Connection::open_with_flags(file, flags)?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;PRAGMA foreign_keys=ON;")?;
    if !write {
        db.execute_batch("PRAGMA query_only=ON;BEGIN")?;
    }
    super::facts::damage::register(&db)?;
    Ok(db)
}
fn check(db: &Connection, application: i64) -> Result<()> {
    let (app, v): (i64, i64) = db.query_row(
        "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(app == application, "Unrecognized history file");
    ensure!(
        v == VERSION,
        "Unsupported history format {v}. Update agentsDash."
    );
    ensure!(
        db.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))? == 4096,
        "Unexpected history page size"
    );
    Ok(())
}
fn validate(db: &Connection) -> Result<()> {
    check(db, APPLICATION)?;
    let (n,len,head,safe):(i64,i64,i64,i64)=db.query_row(
        "SELECT count(*),coalesce(length(uid),0),coalesce(head,-1),coalesce(safe,-1) FROM book WHERE role IN (1,4)",
        [],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    ensure!(
        n == 1 && len == 16 && (0..=head).contains(&safe),
        "Damaged history header"
    );
    db.prepare("SELECT book,kind,key,month,life,number,format,hash,body FROM record LIMIT 0")?;
    Ok(())
}
fn writable(db: &Connection) -> Result<()> {
    db.execute_batch(
        "PRAGMA journal_mode=WAL;PRAGMA synchronous=NORMAL;
        PRAGMA checkpoint_fullfsync=ON;PRAGMA journal_size_limit=16777216;",
    )?;
    db.set_prepared_statement_cache_capacity(48);
    Ok(())
}

impl Folder {
    pub fn new(state: impl Into<PathBuf>) -> Result<Self> {
        let state = state.into();
        ensure!(state.is_absolute(), "History needs an absolute state path");
        let meta = fs::symlink_metadata(&state)?;
        ensure!(
            meta.is_dir() && !platform::linked(&meta),
            "Invalid history directory"
        );
        Ok(Self(state.canonicalize()?))
    }
    pub(crate) fn is_history(path: &Path) -> bool {
        path.file_name().is_some_and(|v| v == "history.sqlite3")
    }
    pub fn path(&self) -> PathBuf {
        Self::history_path(&self.0)
    }
    pub(crate) fn history_path(state: &Path) -> PathBuf {
        state.join("history.sqlite3")
    }
    pub fn backup(&self) -> PathBuf {
        self.0.join("backup.sqlite3")
    }
    pub fn here(&self) -> PathBuf {
        self.0.join("here.sqlite3")
    }
    pub fn gateway(&self) -> PathBuf {
        self.0.join("gateway.sqlite3")
    }
    pub fn keys(&self) -> PathBuf {
        self.0.join("keys")
    }
    /// Bootstrap may precede the writer that creates WAL sidecars. Resolve
    /// the identity without creating them.
    pub(crate) fn own_id(&self) -> Result<Option<[u8; 16]>> {
        let path = self.path();
        if !regular(&path)? {
            return Ok(None);
        }
        let db = read_closed_or_live(&path)?;
        validate(&db)?;
        Ok(Some(db.query_row(
            "SELECT uid FROM book WHERE id=1",
            [],
            |r| r.get(0),
        )?))
    }

    pub fn snapshot(&self) -> Result<Option<Snapshot>> {
        let file = self.path();
        if !regular(&file)? {
            return Ok(None);
        }
        // A read-only SQLite handle can still create missing WAL sidecars.
        // Check the header without opening the pager in that case.
        let [wal, shm, _] = sidecars(&file);
        ensure!(
            regular(&wal)? && regular(&shm)?,
            "History requires a writer to initialize its WAL"
        );
        let db = open(&file, false, false)?;
        validate(&db)?;
        Ok(Some(Snapshot { db }))
    }
    pub fn write(&self, uid: [u8; 16]) -> Result<History> {
        self.initialize(uid, self.lease()?, |_| Ok(()))
    }
    fn lock_file(&self) -> PathBuf {
        self.0.join("app.lock")
    }
    /// The right to write. None while another process has it.
    pub(crate) fn claim(&self) -> Result<Option<Lease>> {
        const ATTEMPTS: usize = 5;
        let lock = self.lock_file();
        regular(&lock)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock)?;
        for _ in 0..ATTEMPTS {
            match file.try_lock() {
                Ok(()) => {
                    return Ok(Some(Lease {
                        _held: Arc::new(Held(file)),
                    }));
                }
                // Perhaps it is only a reader in `claimed`, which is gone in a moment.
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(2)),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
        Ok(None)
    }
    pub(crate) fn lease(&self) -> Result<Lease> {
        self.claim()?.context("History already has a writer")
    }
    /// Whether a process has the right to write. Readers share the lock and never take each other
    /// for a writer.
    pub(crate) fn claimed(&self) -> Result<bool> {
        let file = match File::open(self.lock_file()) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            file => file?,
        };
        match file.try_lock_shared() {
            Ok(()) => {
                file.unlock()?;
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
    pub(crate) fn initialize(
        &self,
        uid: [u8; 16],
        lease: Lease,
        populate: impl FnOnce(&mut Connection) -> Result<()>,
    ) -> Result<History> {
        let path = self.path();
        let part = self.0.join("history.sqlite3.part");
        cleanup(&part)?;
        if !regular(&path)? {
            for s in sidecars(&path) {
                ensure!(!regular(&s)?, "Orphan history sidecar");
            }
            let result = (|| -> Result<()> {
                let mut db = open(&part, true, true)?;
                db.execute_batch("PRAGMA page_size=4096; PRAGMA auto_vacuum=INCREMENTAL;")?;
                writable(&db)?;
                let tx = db.transaction()?;
                begin(&tx, uid)?;
                tx.commit()?;
                populate(&mut db)?;
                validate(&db)?;
                integrity(&db)?;
                db.execute_batch("PRAGMA synchronous=FULL;PRAGMA fullfsync=ON;")?;
                truncate(&db)?;
                drop(db);
                for s in sidecars(&part) {
                    if regular(&s)? {
                        fs::remove_file(s)?;
                    }
                }
                File::options().write(true).open(&part)?.sync_all()?;
                ensure!(!regular(&path)?, "History appeared during initialization");
                fs::rename(&part, &path)?;
                Ok(())
            })();
            if let Err(error) = result {
                cleanup(&part)?;
                return Err(error);
            }
        }
        let db = open(&path, true, false)?;
        validate(&db)?;
        let (id, life, head): (Vec<u8>, i64, i64) = db.query_row(
            "SELECT uid,life,head FROM book WHERE id=1 AND role IN (1,4)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        ensure!(id == uid, "History belongs to a different computer");
        writable(&db)?;
        keep_types(&db)?;
        db.execute(
            "INSERT OR REPLACE INTO start VALUES(1,?,?,randomblob(16))",
            params![head.checked_add(1).context("Sequence overflow")?, life],
        )?;
        Ok(History {
            db,
            folder: self.clone(),
            _lease: lease,
        })
    }
}

fn begin(db: &Connection, uid: [u8; 16]) -> Result<()> {
    db.execute_batch(include_str!("schema.sql"))?;
    db.pragma_update(None, "application_id", APPLICATION)?;
    db.pragma_update(None, "user_version", VERSION)?;
    db.execute("INSERT INTO book VALUES(1,?,1,1,0,0,NULL,NULL)", [uid])?;
    db.execute_batch("INSERT INTO meta VALUES('revision',0),('link_rule',1),('sum_rule',1),('folded',0),('imported',0)")?;
    for (id, name) in crate::history::store::NAMES {
        db.execute("INSERT INTO name VALUES(?,?)", params![id, name])?;
    }
    crate::history::store::identity::start(db)?;
    db.execute(
        "INSERT INTO meta VALUES('generation',?)",
        [i64::from_be_bytes(uid[..8].try_into()?).max(1)],
    )?;
    Ok(())
}
/// Rebuilds early non-STRICT `meta` tables so SQLite `ANY` affinity does not coerce
/// numeric-looking text, keeping the same columns and format.
fn keep_types(db: &Connection) -> Result<()> {
    let sql = "SELECT strict FROM pragma_table_list WHERE schema='main' AND name='meta'";
    if db.query_row(sql, [], |r| r.get(0))? {
        return Ok(());
    }
    let mut schema = include_str!("schema.sql").split(';').map(str::trim);
    let table = schema.find(|sql| sql.starts_with("CREATE TABLE meta("));
    let tx = db.unchecked_transaction()?;
    tx.execute_batch("ALTER TABLE meta RENAME TO old_meta")?;
    tx.execute_batch(table.context("History schema")?)?;
    tx.execute_batch("INSERT INTO meta SELECT key,value FROM old_meta; DROP TABLE old_meta;")?;
    Ok(tx.commit()?)
}
/// A history of nobody, for a reader that finds no file.
pub(super) fn empty() -> Result<Connection> {
    let db = memory()?;
    begin(&db, [0; 16])?;
    Ok(db)
}

fn truncate(db: &Connection) -> Result<()> {
    let busy: i64 = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    ensure!(busy == 0, "History checkpoint is busy");
    Ok(())
}
fn integrity(db: &Connection) -> Result<()> {
    ensure!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
        "Damaged history file"
    );
    Ok(())
}
pub(crate) fn corrupt(error: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    error.chain().any(|cause| {
        cause
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code)
            .is_some_and(|code| matches!(code, DatabaseCorrupt | NotADatabase))
    })
}
/// A full disk stops the writer while reading continues.
pub(crate) fn full(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code)
            == Some(rusqlite::ErrorCode::DiskFull)
            || cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull)
    })
}

impl Folder {
    fn suspicion(&self) -> PathBuf {
        self.0.join("history.suspect")
    }
    /// Reading failed while the history was in use. The next start looks at
    /// every page of the file, which takes too long to do it each time.
    pub(crate) fn suspect(&self, error: &anyhow::Error) {
        if corrupt(error)
            && let Err(error) = fs::write(self.suspicion(), b"")
        {
            eprintln!("Could not note the damaged history: {error}");
        }
    }
    /// Damage inside a readable file. The resident repairs it without a restart.
    pub(crate) fn note(&self, error: &anyhow::Error) {
        if let Some(what) = super::facts::damage::found(error) {
            super::facts::damage::leave(&self.repairs(), what);
        }
    }
    pub(crate) fn repairs(&self) -> PathBuf {
        self.0.join("history.repair")
    }
    fn unreadable(&self, file: &Path) -> Result<bool> {
        if fs::metadata(file)?.len() == 0 {
            return Ok(true);
        }
        let suspect = regular(&self.suspicion())?;
        let result = open(file, true, false).and_then(|db| {
            validate(&db)?;
            if suspect {
                let state: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
                return Ok(state != "ok");
            }
            Ok(false)
        });
        match result {
            Err(error) if corrupt(&error) => Ok(true),
            // A newer or foreign file is not damage. The caller names the reason.
            other => {
                if suspect && matches!(other, Ok(false)) {
                    fs::remove_file(self.suspicion())?;
                }
                Ok(other.unwrap_or(false))
            }
        }
    }
    fn salvage(&self) -> PathBuf {
        self.0.join("history.salvage.sqlite3")
    }
    fn relocate(from: &Path, to: &Path) -> Result<()> {
        for (from, to) in sidecars(from).iter().zip(sidecars(to)) {
            if regular(from)? {
                fs::rename(from, to)?;
            }
        }
        Ok(())
    }
    /// Moves a history that SQLite cannot read out of the way. A rescue that was
    /// interrupted before a new file existed starts over from the same file.
    /// Only the process with the lease does it.
    pub(crate) fn set_aside(&self, _: &Lease) -> Result<Option<Connection>> {
        let (path, work) = (self.path(), self.salvage());
        let present = regular(&path)?;
        if !present && !regular(&work)? {
            return Ok(None);
        }
        if present {
            self.keep_damaged()?;
            if !self.unreadable(&path)? {
                return Ok(None);
            }
            fs::rename(&path, &work)?;
            if regular(&self.suspicion())? {
                fs::remove_file(self.suspicion())?;
            }
        }
        // The log belongs to the file it was written for, also after a kill
        // between two of these renames.
        Self::relocate(&path, &work)?;
        let db = Connection::open_with_flags(
            &work,
            OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        // Its bytes stay as they are for a later repair by hand.
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        Ok(Some(db))
    }
    /// A free name for a damaged file. A log of that name can be all that is left of an earlier one.
    fn unused(&self, name: &str) -> Result<PathBuf> {
        let day = chrono::Local::now().format("%Y-%m-%d");
        let mut names = (1..).map(|n| match n {
            1 => self.0.join(format!("{name}.damaged-{day}.sqlite3")),
            n => self.0.join(format!("{name}.damaged-{day}-{n}.sqlite3")),
        });
        let free = |path: &PathBuf| !path.exists() && sidecars(path).iter().all(|p| !p.exists());
        names.find(free).context("No name for a damaged file")
    }
    /// The new file exists. Nothing deletes the damaged one.
    pub(crate) fn keep_damaged(&self) -> Result<()> {
        let work = self.salvage();
        if regular(&work)? {
            let kept = self.unused("history")?;
            Self::relocate(&work, &kept)?;
            fs::rename(&work, &kept)?;
        }
        Ok(())
    }
    /// The backup of a book that this computer has given up makes room for one
    /// of its present book. It is kept as long as replaced rows are.
    pub(crate) fn retire_backup(&self) -> Result<()> {
        let from = self.backup();
        let to = self.0.join("backup.former.sqlite3");
        cleanup(&to)?;
        fs::rename(&from, &to)?;
        Self::relocate(&from, &to)
    }
    pub(crate) fn expire_backup(&self, age: Duration) -> Result<()> {
        let former = self.0.join("backup.former.sqlite3");
        if regular(&former)?
            && fs::metadata(&former)?
                .modified()?
                .elapsed()
                .unwrap_or_default()
                > age
        {
            cleanup(&former)?;
        }
        Ok(())
    }
}
impl Snapshot {
    pub fn verify_file(&self) -> Result<()> {
        integrity(&self.db)
    }
    pub fn head(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT head FROM book WHERE id=1", [], |r| r.get(0))?)
    }
}
impl History {
    pub fn folder(&self) -> &Folder {
        &self.folder
    }
    pub fn checkpoint(&self) -> Result<()> {
        truncate(&self.db)
    }
    pub fn close(self) -> Result<()> {
        self.checkpoint()
    }
}
/// The connection takes a closed file for one that never changes.
fn read_closed_or_live(file: &Path) -> Result<Connection> {
    let [wal, shm, journal] = sidecars(file);
    // A writer that opens or closes the file makes or removes both, one after the other.
    let settled = std::time::Instant::now() + Duration::from_millis(200);
    while regular(&wal)? != regular(&shm)? && std::time::Instant::now() < settled {
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut open_files = false;
    for side in sidecars(file) {
        open_files |= regular(&side)?;
    }
    if open_files {
        ensure!(!regular(&journal)?, "Unfinished source journal");
        ensure!(regular(&wal)? && regular(&shm)?, "Incomplete source WAL");
        return open(file, false, false);
    }
    // Closed, checkpointed databases have no WAL sidecars. Use immutable mode only for a
    // closed file with no outstanding journal.
    let mut uri =
        url::Url::from_file_path(file).map_err(|_| anyhow::anyhow!("Invalid source path"))?;
    uri.set_query(Some("immutable=1"));
    let db = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    db.execute_batch("PRAGMA trusted_schema=OFF;PRAGMA query_only=ON;BEGIN")?;
    super::facts::damage::register(&db)?;
    Ok(db)
}

impl Folder {
    pub(crate) fn gateway_writer(&self) -> Result<Connection> {
        let file = self.gateway();
        if !regular(&file)? {
            for side in sidecars(&file) {
                ensure!(!regular(&side)?, "Orphan gateway sidecar");
            }
        }
        let db = open(&file, true, true)?;
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        Ok(db)
    }
}
const LOCAL: i64 = 0x61674c33;

/// Outcome for `here.sqlite3` after it became unreadable.
#[derive(Debug, PartialEq)]
pub(crate) struct Lost {
    /// The name of the file now. None when there was none.
    pub kept: Option<String>,
}

impl Folder {
    /// Moves unreadable settings out of the way and resets to defaults. `expected` indicates
    /// settings previously existed. Only the resident calls this, before anything else uses them.
    pub(crate) fn mend_local(&self, expected: bool) -> Result<Option<Lost>> {
        let file = self.here();
        let present = regular(&file)?;
        if present && !self.local_damaged()? {
            return Ok(None);
        }
        let mut left = present;
        for side in sidecars(&file) {
            left |= regular(&side)?;
        }
        if !left && !expected {
            return Ok(None);
        }
        let kept = left.then(|| self.unused("here")).transpose()?;
        if let Some(kept) = &kept {
            // The log can follow after a kill, because nothing is made while one is left.
            if present {
                fs::rename(&file, kept)?;
            }
            Self::relocate(&file, kept)?;
        }
        self.local_db(true)?;
        let name = |path: PathBuf| path.file_name().map(|v| v.to_string_lossy().into_owned());
        Ok(Some(Lost {
            kept: kept.and_then(name),
        }))
    }
    fn local_damaged(&self) -> Result<bool> {
        if fs::metadata(self.here())?.len() == 0 {
            return Ok(true);
        }
        let state = self.local_db(true).and_then(|db| {
            let db = db.context("No local settings")?;
            Ok(db.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0))?)
        });
        match state {
            Ok(state) => Ok(state != "ok"),
            Err(error) if corrupt(&error) => Ok(true),
            // A newer or foreign file is not damage.
            Err(error) => Err(error),
        }
    }

    /// The resident is the only initializer. An interrupted creation can
    /// leave a scratch file, never a partially initialized settings file.
    pub(crate) fn local_db(&self, write: bool) -> Result<Option<Connection>> {
        let file = self.here();
        if !regular(&file)? {
            if !write {
                return Ok(None);
            }
            for side in sidecars(&file) {
                ensure!(!regular(&side)?, "Orphan local sidecar");
            }
            let part = self.0.join("here.sqlite3.part");
            cleanup(&part)?;
            let db = open(&part, true, true)?;
            db.execute_batch(
                "PRAGMA page_size=4096;PRAGMA secure_delete=ON;PRAGMA synchronous=FULL",
            )?;
            let tx = db.unchecked_transaction()?;
            tx.execute_batch(include_str!("local/schema.sql"))?;
            tx.pragma_update(None, "application_id", LOCAL)?;
            tx.pragma_update(None, "user_version", VERSION)?;
            tx.commit()?;
            drop(db);
            ensure!(!regular(&file)?, "Local settings already initialized");
            fs::rename(&part, &file)?;
        }
        let db = if write {
            open(&file, true, false)?
        } else {
            read_closed_or_live(&file)?
        };
        check(&db, LOCAL)?;
        if write {
            writable(&db)?;
            db.execute_batch(
                "PRAGMA secure_delete=ON; PRAGMA synchronous=FULL;PRAGMA fullfsync=ON",
            )?;
        }
        Ok(Some(db))
    }
}

const BACKUP: i64 = 0x61674233;
impl Folder {
    /// The network data of this computer, to read in one transaction.
    pub(crate) fn gateway_snapshot(&self) -> Result<Option<Connection>> {
        let file = self.gateway();
        let present = regular(&file)?;
        present.then(|| read_closed_or_live(&file)).transpose()
    }
    /// The same for a command that begins its own transactions.
    pub(crate) fn gateway_reader(&self) -> Result<Option<Connection>> {
        let source = self.gateway_snapshot()?;
        if let Some(db) = &source {
            db.execute_batch("COMMIT")?;
        }
        Ok(source)
    }
    pub(crate) fn archive(&self, write: bool) -> Result<Connection> {
        let file = self.backup();
        if write && !regular(&file)? {
            let part = self.0.join("backup.sqlite3.part");
            cleanup(&part)?;
            let db = open(&part, true, true)?;
            db.execute_batch("PRAGMA page_size=4096;PRAGMA auto_vacuum=INCREMENTAL;")?;
            writable(&db)?;
            let tx = db.unchecked_transaction()?;
            let schema = include_str!("schema.sql")
                .split("CREATE TABLE file(")
                .next()
                .context("History schema")?;
            tx.execute_batch(schema)?;
            tx.execute_batch("CREATE TABLE place(id INTEGER PRIMARY KEY,data BLOB NOT NULL)")?;
            tx.execute_batch(super::backup::SCHEMA)?;
            tx.pragma_update(None, "application_id", BACKUP)?;
            tx.pragma_update(None, "user_version", VERSION)?;
            tx.commit()?;
            truncate(&db)?;
            drop(db);
            for side in sidecars(&part) {
                if regular(&side)? {
                    fs::remove_file(side)?;
                }
            }
            fs::rename(&part, &file)?;
        }
        ensure!(regular(&file)?, "No history backup");
        let db = if !write && !regular(&sidecars(&file)[0])? {
            let mut uri = url::Url::from_file_path(file)
                .map_err(|_| anyhow::anyhow!("Invalid backup path"))?;
            uri.set_query(Some("immutable=1"));
            let db = Connection::open_with_flags(
                uri.as_str(),
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
            )?;
            db.execute_batch("PRAGMA trusted_schema=OFF;PRAGMA query_only=ON;BEGIN")?;
            db
        } else {
            open(&file, write, false)?
        };
        check(&db, BACKUP)?;
        if write {
            writable(&db)?;
            db.execute_batch("PRAGMA synchronous=FULL; PRAGMA fullfsync=ON")?;
        }
        Ok(db)
    }
}

pub(crate) fn memory() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    super::facts::damage::register(&db)?;
    Ok(db)
}
