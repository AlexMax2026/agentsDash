//! Which books of a history a snapshot counts, and whose an event is.
use super::{Moment, Snapshot};
use crate::{
    history::derive::books::{self, Counted},
    history::store::{ids::EventId, meta},
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::{cell::RefCell, collections::HashMap, ops::Range};

type Book = [u8; 16];

pub(crate) struct Books {
    chosen: Vec<Counted>,
    /// The last change of a session that is not simply that of one book. It has a place of its
    /// own behind the books, because a book that is not selected can change it.
    mixed: Option<i64>,
    homes: RefCell<HashMap<u32, Home>>,
}

#[derive(Clone)]
enum Home {
    One(i64),
    /// The books by the share of the numbers that each has.
    Shared(Vec<u8>),
}

impl Books {
    pub(crate) fn new(chosen: Vec<Counted>, mixed: Option<i64>) -> Self {
        Self {
            chosen,
            mixed,
            homes: RefCell::default(),
        }
    }

    fn revision(&self) -> i64 {
        let books = self.chosen.iter().map(|book| book.revision);
        books.chain(self.mixed).sum()
    }

    /// The numbers of a file that replaced another one start over, so the generation of each book
    /// has that of the file in it.
    pub(super) fn moments(&self, db: &Connection) -> Result<impl Iterator<Item = Moment>> {
        let file = meta::int(db, "generation")?.context("The history has no generation")?;
        let books = self.chosen.iter();
        let books = books.map(|book| {
            let name = format!("{:032x}", u128::from_be_bytes(book.uid));
            (name, book.since, book.revision)
        });
        let mixed = self.mixed.map(|revision| ("mixed".to_owned(), 0, revision));
        Ok(books
            .chain(mixed)
            .map(move |(name, since, revision)| Moment {
                generation: stable(&[file, since], &name),
                computer: Some(name.into()),
                rule: books::rule(),
                revision,
            }))
    }

    pub(super) fn revisions(
        &self,
        db: &Connection,
        place: usize,
        days: Range<u32>,
    ) -> Result<Vec<(u32, i64)>> {
        let book = match self.chosen.get(place) {
            Some(book) => book.id,
            None => 0,
        };
        let sql = match book {
            1 => "SELECT day,revision FROM day WHERE ?1=1 AND day>=?2 AND day<?3 ORDER BY day",
            _ => {
                "SELECT day,revision FROM book_day WHERE book=?1 AND day>=?2 AND day<?3 ORDER BY day"
            }
        };
        Ok(db
            .prepare_cached(sql)?
            .query_map(params![book, days.start, days.end], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn uid(&self, book: i64) -> Option<Book> {
        let mut chosen = self.chosen.iter();
        chosen
            .find(|counted| counted.id == book)
            .map(|counted| counted.uid)
    }

    /// The books that have events of a session, each with the first number that these have here.
    pub(super) fn shares(&self, db: &Connection, session: u32) -> Result<Vec<(i64, u32)>> {
        match self.home(db, session)? {
            Home::One(book) => Ok(vec![(book, 0)]),
            Home::Shared(shared) => books::shares(&shared),
        }
    }

    fn home(&self, db: &Connection, session: u32) -> Result<Home> {
        if let Some(home) = self.homes.borrow().get(&session) {
            return Ok(home.clone());
        }
        let shared = match self.mixed {
            Some(_) => db
                .prepare_cached("SELECT books FROM mixed WHERE session=?")?
                .query_row([session], |r| r.get(0))
                .optional()?,
            None => None,
        };
        let home = match shared {
            Some(books) => Home::Shared(books),
            None => {
                let mut query = db.prepare_cached("SELECT book FROM part WHERE session=?")?;
                let mut parts = query.query([session])?;
                let mut home = 1;
                while let Some(row) = parts.next()? {
                    let book = row.get(0)?;
                    // The part of a copy that does not count yet says nothing.
                    if book != 1 && self.uid(book).is_some() {
                        home = book;
                    }
                }
                Home::One(home)
            }
        };
        self.homes.borrow_mut().insert(session, home.clone());
        Ok(home)
    }
}

fn stable(numbers: &[i64], name: &str) -> i64 {
    let mut hash = blake3::Hasher::new();
    for number in numbers.iter().chain([&books::rule()]) {
        hash.update(&number.to_le_bytes());
    }
    let bytes = hash.update(name.as_bytes()).finalize().as_bytes()[..8].try_into();
    i64::from_le_bytes(bytes.expect("eight of 32 bytes")) & i64::MAX | 1
}

impl Snapshot {
    pub(crate) fn of_books(db: Connection, books: Books) -> Result<Self> {
        let mut snapshot = Self::from_connection(db, false)?;
        let generations = books.moments(&snapshot.db)?.map(|moment| moment.generation);
        let generations: Vec<i64> = [snapshot.generation]
            .into_iter()
            .chain(generations)
            .collect();
        snapshot.generation = stable(&generations, "");
        snapshot.revision = books.revision();
        snapshot.books = Some(books);
        Ok(snapshot)
    }

    /// The computer with the latest event of a session, and whether that is this one. None without books.
    pub(crate) fn home(&self, session: u32) -> Result<Option<(Book, bool)>> {
        let Some(books) = &self.books else {
            return Ok(None);
        };
        let latest = self.origins(session)?.first().copied();
        Ok(latest.map(|uid| (uid, books.uid(1) == Some(uid))))
    }

    /// The moment up to which the history of each selected computer is complete, by its own clock, as
    /// far as it says so.
    pub(crate) fn ends(&self) -> Result<Vec<(Book, i64)>> {
        let mut ends = Vec::new();
        for book in self.books.iter().flat_map(|books| &books.chosen) {
            let end = crate::history::follow::end_db(&self.db, book.uid)?;
            ends.extend(end.map(|end| (book.uid, end)));
        }
        Ok(ends)
    }

    /// The book that an event counts for. None without books and for one that is not selected.
    pub fn event_book(&self, id: i64) -> Result<Option<Book>> {
        Ok(self.origin(id)?.map(|(uid, _)| uid))
    }

    /// The same with the number that the reader of this computer alone gives its own event.
    pub(super) fn origin(&self, id: i64) -> Result<Option<(Book, Option<i64>)>> {
        let Some(books) = &self.books else {
            return Ok(None);
        };
        let event = EventId::unpack(id)?;
        let (book, seq) = match books.home(&self.db, event.session)? {
            Home::One(book) => (book, event.seq),
            Home::Shared(shared) => books::origin(&shared, event.seq)?,
        };
        let Some(uid) = books.uid(book) else {
            return Ok(None);
        };
        let own = (book == 1).then(|| EventId { seq, ..event }.pack());
        Ok(Some((uid, own.transpose()?)))
    }

    pub(crate) fn has_books(&self) -> bool {
        self.books.is_some()
    }

    /// The history itself, for what is no event. The numbers of a page and these are of one moment.
    pub(crate) fn records(&self) -> &Connection {
        &self.db
    }

    /// The selected books, by their number here.
    pub(crate) fn chosen(&self) -> impl Iterator<Item = (i64, Book)> {
        let books = self.books.iter().flat_map(|books| &books.chosen);
        books.map(|book| (book.id, book.uid))
    }

    /// The other computers whose complete history here has an event, wherever it counts.
    pub(crate) fn others_with(&self, key: u64) -> Result<Vec<Book>> {
        books::others_with(&self.db, key)
    }

    /// The selected books with events of a session, the one with the latest event first.
    pub(super) fn origins(&self, session: u32) -> Result<Vec<Book>> {
        let Some(books) = &self.books else {
            return Ok(Vec::new());
        };
        if let Home::One(book) = books.home(&self.db, session)? {
            return Ok(books.uid(book).into_iter().collect());
        }
        let mut found = self
            .db
            .prepare_cached(
                "SELECT v.last,v.variant FROM mixed m JOIN mixed_session v ON v.stamp=m.stamp
                 WHERE m.session=? AND v.variant>0",
            )?
            .query_map([session], |r| Ok((r.get(0)?, r.get(1)?)))?
            .filter_map(|row| match row {
                Ok((last, book)) => Some(Ok((last, books.uid(book)?))),
                Err(error) => Some(Err(error)),
            })
            .collect::<rusqlite::Result<Vec<(i64, Book)>>>()?;
        found.sort_unstable_by(|a, b| b.cmp(a));
        Ok(found.into_iter().map(|(_, uid)| uid).collect())
    }
}
