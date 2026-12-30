//! Rows of another computer on their way into the tables. Changes to an
//! already-derived copy are updated in the same transaction.
use super::*;
use crate::history::derive::books;
pub(super) use crate::history::derive::session::of_key as session;

pub(super) struct Changes<'a> {
    db: &'a Connection,
    book: i64,
    derived: books::Changes<'a>,
}
impl<'a> Changes<'a> {
    pub fn new(db: &'a Connection, book: i64) -> Result<Self> {
        Ok(Self {
            db,
            book,
            derived: books::Changes::new(db, book)?,
        })
    }

    pub fn store(&mut self, uid: &Id, row: &WireRow, force: bool) -> Result<Option<i64>> {
        let before = self.derived.held(row.kind, &row.key)?;
        let id = rows::store(self.db, self.book, uid, row, force)?;
        if id.is_some() {
            (self.derived).judge(row.kind, &row.key, row.format, row.body.as_deref())?;
            let full = row.body.as_deref().filter(|_| row.format == 1);
            match before {
                books::Held::Body(before) => {
                    self.derived
                        .replaced(row.kind, &row.key, before.as_deref(), full)?;
                }
                books::Held::Damaged => self.derived.repaired(row.kind, &row.key, full)?,
            }
        }
        Ok(id)
    }

    pub fn derive(self) -> Result<()> {
        self.derived.derive()
    }
}
