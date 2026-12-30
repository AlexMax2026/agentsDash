use super::{
    Damaged, Kind, MAX_BODY, SOUND,
    damage::{self, blame},
    end, take,
};
use crate::{
    history::store::codec::Reader,
    history::{History, Snapshot},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Change {
    pub kind: Kind,
    pub key: Vec<u8>,
    pub month: i64,
    pub format: u32,
    pub body: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct Record {
    pub change: Change,
    pub life: i64,
    pub number: i64,
    pub hash: [u8; 16],
}

/// Borrowed representation also used to authenticate newer, opaque row types.
pub(crate) struct Row<'a> {
    pub kind: i64,
    pub key: &'a [u8],
    pub month: i64,
    pub format: u32,
    pub body: Option<&'a [u8]>,
}

impl Row<'_> {
    pub fn digest(&self, uid: &[u8; 16], life: i64, number: i64) -> [u8; 16] {
        let mut h = blake3::Hasher::new();
        h.update(b"agentsDash row 1")
            .update(uid)
            .update(&self.kind.to_le_bytes())
            .update(&(self.key.len() as u64).to_le_bytes())
            .update(self.key);
        for value in [
            self.month,
            life,
            number,
            self.format.into(),
            i64::from(self.body.is_some()),
        ] {
            h.update(&value.to_le_bytes());
        }
        h.update(self.body.unwrap_or_default());
        h.finalize().as_bytes()[..16].try_into().unwrap()
    }
    pub fn verify(&self, uid: &[u8; 16], life: i64, number: i64, hash: [u8; 16]) -> Result<()> {
        ensure!(
            self.kind > 0
                && self.format > 0
                && self.month >= 0
                && !self.key.is_empty()
                && self.key.len() <= MAX_BODY
                && self.body.is_none_or(|body| body.len() <= MAX_BODY),
            "Invalid record header"
        );
        if let Ok(kind) = Kind::try_from(self.kind)
            && kind.definition().formats.contains(&self.format)
        {
            kind.validate(self.month, self.format)?;
        }
        ensure!(
            life > 0 && number > 0 && self.digest(uid, life, number) == hash,
            "Damaged history record"
        );
        Ok(())
    }
}

impl Change {
    pub fn new(kind: Kind, key: Vec<u8>, month: i64, body: Vec<u8>) -> Self {
        Self {
            kind,
            key,
            month,
            body: Some(body),
            format: kind.definition().writing,
        }
    }
    fn borrowed(&self) -> Row<'_> {
        Row {
            kind: self.kind as i64,
            key: &self.key,
            month: self.month,
            format: self.format,
            body: self.body.as_deref(),
        }
    }
    pub fn digest(&self, uid: &[u8; 16], life: i64, number: i64) -> [u8; 16] {
        self.borrowed().digest(uid, life, number)
    }
    fn equivalent(&self, other: &Change) -> Result<bool> {
        if self.month != other.month || self.format != other.format {
            return Ok(false);
        }
        if self.body == other.body {
            return Ok(true);
        }
        let (Some(a), Some(b)) = (&self.body, &other.body) else {
            return Ok(false);
        };
        match self.kind {
            Kind::Events if self.format == 1 => {
                let mut a = Reader::new(a);
                let mut b = Reader::new(b);
                ensure!(
                    a.byte() == 1 && b.byte() == 1,
                    "Unexpected event block version"
                );
                for _ in 0..2 {
                    if super::decompress(take(&mut a)?)? != super::decompress(take(&mut b)?)? {
                        return Ok(false);
                    }
                }
                end(&a)?;
                end(&b)?;
                Ok(true)
            }
            Kind::Limits | Kind::Signin => Ok(super::decompress(a)? == super::decompress(b)?),
            _ => Ok(false),
        }
    }
}
impl Record {
    pub fn verify(&self, uid: &[u8; 16]) -> Result<()> {
        self.change
            .kind
            .validate(self.change.month, self.change.format)?;
        ensure!(
            self.life > 0
                && self.number > 0
                && self.hash == self.change.digest(uid, self.life, self.number),
            "Damaged history record"
        );
        Ok(())
    }
}
fn load(db: &Connection, kind: Kind, key: &[u8]) -> Result<Option<(i64, Record)>> {
    Ok(db.prepare_cached("SELECT id,month,life,number,format,hash,body FROM record WHERE book=1 AND kind=? AND key=?")?.query_row(params![kind as i64,key],|r|Ok((r.get(0)?,Record{
        change:Change{kind,key:key.to_vec(),month:r.get(1)?,format:r.get(4)?,body:r.get(6)?},
        life:r.get(2)?, number:r.get(3)?,hash:r.get(5)?,
    }))).optional()?)
}
/// The body of a record of this computer. None for one that is withdrawn, damaged or not there.
pub(crate) fn own_body(db: &Connection, kind: Kind, key: &[u8]) -> Result<Option<Vec<u8>>> {
    Ok(db
        .prepare_cached(&format!(
            "SELECT r.body FROM record r JOIN book b ON b.id=r.book
             WHERE r.book=1 AND r.kind=? AND r.key=? AND r.body IS NOT NULL AND {SOUND}"
        ))?
        .query_row(params![kind as i64, key], |r| r.get(0))
        .optional()?)
}
fn proof(db: &Connection, kind: Kind, month: i64, delta: i64, digest: [u8; 16]) -> Result<()> {
    let (rows, sum): (i64, [u8; 16]) = db
        .prepare_cached("SELECT rows,sum FROM proof WHERE book=1 AND kind=? AND month=?")?
        .query_row(params![kind as i64, month], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or_default();
    let rows = rows + delta;
    let digest = u128::from_le_bytes(digest);
    let old = u128::from_le_bytes(sum);
    let sum = if delta > 0 {
        old.wrapping_add(digest)
    } else {
        old.wrapping_sub(digest)
    };
    ensure!(
        rows > 0 || (rows == 0 && sum == 0),
        "Inconsistent monthly proof"
    );
    if rows == 0 {
        db.execute(
            "DELETE FROM proof WHERE book=1 AND kind=? AND month=?",
            params![kind as i64, month],
        )?;
    } else {
        db.prepare_cached("INSERT OR REPLACE INTO proof VALUES(1,?,?,?,?)")?
            .execute(params![kind as i64, month, rows, sum.to_le_bytes()])?;
    }
    Ok(())
}

/// Caller owns an immediate transaction. Unchanged records keep their exact bytes and sequence.
pub(crate) fn put_record(db: &Connection, c: &Change) -> Result<(i64, bool)> {
    store_record(db, c, None)
}
pub(crate) fn store_record(
    db: &Connection,
    c: &Change,
    assigned: Option<i64>,
) -> Result<(i64, bool)> {
    ensure!(!db.is_autocommit(), "History change outside transaction");
    c.kind.validate(c.month, c.format)?;
    ensure!(
        !c.key.is_empty()
            && c.key.len() <= MAX_BODY
            && c.body.as_ref().is_none_or(|v| v.len() <= MAX_BODY),
        "Invalid record size"
    );
    let (uid, life, head): ([u8; 16], i64, i64) = db
        .prepare_cached("SELECT uid,life,head FROM book WHERE id=1 AND role IN (1,4)")?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let missing: Option<(i64, [u8; 16])> = db
        .prepare_cached("SELECT month,hash FROM missing WHERE book=1 AND kind=? AND key=?")?
        .query_row(params![c.kind as i64, c.key], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    if let Some((month, hash)) = missing {
        match c.kind {
            // What only the damaged row had would be lost without a trace. These rows end with
            // their hour or day, so little stays out.
            Kind::Limits | Kind::Signin | Kind::Traffic => return Ok((0, false)),
            Kind::Events if c.body.is_some() => {
                anyhow::bail!("Repair the missing record before changing it")
            }
            // The new row says everything that the old one said.
            _ => {}
        }
        proof(db, c.kind, month, -1, hash)?;
        db.prepare_cached("DELETE FROM missing WHERE book=1 AND kind=? AND key=?")?
            .execute(params![c.kind as i64, c.key])?;
    } else if let Some((id, prev)) = load(db, c.kind, &c.key)? {
        blame(prev.verify(&uid), Damaged::Row(id))?;
        if c.equivalent(&prev.change)? {
            return Ok((id, false));
        }
        proof(db, c.kind, prev.change.month, -1, prev.hash)?;
    }
    let n = match assigned {
        Some(n) => {
            ensure!((1..=head).contains(&n), "Unknown history sequence");
            n
        }
        None => head.checked_add(1).context("History sequence overflow")?,
    };
    let hash = c.digest(&uid, life, n);
    let id=db.prepare_cached("INSERT INTO record(book,kind,key,month,life,number,format,hash,body) VALUES(1,?,?,?,?,?,?,?,?) ON CONFLICT(book,kind,key) DO UPDATE SET month=excluded.month,life=excluded.life,number=excluded.number,format=excluded.format,hash=excluded.hash,body=excluded.body RETURNING id")?
        .query_row(params![c.kind as i64,c.key,c.month,life,n,c.format,hash,c.body],|r|r.get(0))?;
    proof(db, c.kind, c.month, 1, hash)?;
    if assigned.is_none() {
        db.prepare_cached("UPDATE book SET head=? WHERE id=1")?
            .execute([n])?;
    }
    Ok((id, true))
}

impl History {
    pub fn apply(&mut self, changes: &[Change]) -> Result<usize> {
        let tx = self.db.transaction()?;
        let mut count = 0;
        for c in changes {
            ensure!(c.kind != Kind::Events, "Events need the history writer");
            count += usize::from(super::put_record(&tx, c)?.1);
        }
        tx.commit()?;
        Ok(count)
    }
    pub fn sync(&self) -> Result<i64> {
        sync(&self.db)
    }
}
pub(crate) fn sync(db: &Connection) -> Result<i64> {
    ensure!(db.is_autocommit(), "Cannot sync inside a transaction");
    db.execute_batch("PRAGMA synchronous=FULL;PRAGMA fullfsync=ON")?;
    let result = db.query_row(
        "UPDATE book SET safe=head WHERE id=1 RETURNING safe",
        [],
        |r| r.get(0),
    );
    db.execute_batch("PRAGMA synchronous=NORMAL;PRAGMA fullfsync=OFF")?;
    Ok(result?)
}

impl Snapshot {
    pub fn get(&self, kind: Kind, key: &[u8]) -> Result<Option<Record>> {
        let uid = self
            .db
            .query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
        let item = load(&self.db, kind, key)?.map(|(_, v)| v);
        if let Some(row) = &item {
            row.verify(&uid)?;
        }
        Ok(item)
    }
    pub fn verify(&self) -> Result<usize> {
        self.verify_file()?;
        verify(&self.db)
    }
}

pub fn verify(db: &Connection) -> Result<usize> {
    let mut observed = BTreeMap::<(i64, i64, i64), (i64, u128)>::new();
    let mut scan=db.prepare("SELECT b.id,b.uid,r.kind,r.key,r.month,r.life,r.number,r.format,r.hash,r.body,r.id FROM record r JOIN book b ON b.id=r.book WHERE NOT EXISTS(SELECT 1 FROM missing m WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key)")?;
    let mut rows = scan.query([])?;
    let mut n = 0;
    while let Some(r) = rows.next()? {
        let kind: i64 = r.get(2)?;
        let month = r.get(4)?;
        let row = Row {
            kind,
            month,
            key: r.get_ref(3)?.as_blob()?,
            format: r.get(7)?,
            body: r.get_ref(9)?.as_blob_or_null()?,
        };
        let hash = r.get(8)?;
        let checked = row.verify(&r.get(1)?, r.get(5)?, r.get(6)?, hash);
        blame(checked, Damaged::Row(r.get(10)?)).inspect_err(|error| {
            if let Some(what) = damage::found(error) {
                damage::note(db, what);
            }
        })?;
        let g = observed.entry((r.get(0)?, kind, month)).or_default();
        g.0 += 1;
        g.1 = g.1.wrapping_add(u128::from_le_bytes(hash));
        n += 1;
    }
    let mut missing = db.prepare("SELECT book,kind,month,hash FROM missing")?;
    let mut rows = missing.query([])?;
    while let Some(r) = rows.next()? {
        let g = observed
            .entry((r.get(0)?, r.get(1)?, r.get(2)?))
            .or_default();
        g.0 += 1;
        g.1 = g.1.wrapping_add(u128::from_le_bytes(r.get(3)?));
    }
    let mut q = db.prepare("SELECT book,kind,month,rows,sum FROM proof")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        ensure!(
            observed.remove(&(r.get(0)?, r.get(1)?, r.get(2)?))
                == Some((r.get(3)?, u128::from_le_bytes(r.get(4)?))),
            "Incorrect monthly proof"
        );
    }
    ensure!(observed.is_empty(), "Missing monthly proof");
    Ok(n)
}
