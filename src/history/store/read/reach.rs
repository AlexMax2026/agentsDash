//! The computers of a page: this one and those whose complete history is here.
use super::Snapshot;
use crate::{
    history::{Folder, derive::books, local::computer_name},
    infra::{now, paths::Paths},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{ops::Range, sync::Arc};

const HERE: &str = "here";
/// How long after its last word a computer counts as up to date, in ms.
const RECENT: i64 = 120_000;

#[derive(Clone, Debug, Serialize)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub here: bool,
    /// When it last answered. None for this computer.
    pub updated: Option<i64>,
    /// "current", "behind" or "incomplete", which is a copy that does not count yet.
    pub state: &'static str,
}

/// Whose statistics a report reads.
#[derive(Clone)]
pub struct Reach {
    /// None for this computer without any other.
    books: Option<Picked>,
    /// This computer first. Empty while there is no other.
    pub(super) computers: Vec<Computer>,
    /// Whether this computer counts.
    here: bool,
}

#[derive(Clone)]
enum Picked {
    /// Every one that counts when it is opened, which can be one more than now.
    All,
    Only(Option<[u8; 16]>),
}

impl Reach {
    /// `filter` is empty for all computers, "here" or an identifier. One that nobody has selects
    /// nothing.
    pub fn new(paths: &Paths, filter: &str) -> Result<Self> {
        let (computers, only) = known(paths, filter)?;
        let here = computers
            .first()
            .is_none_or(|own| filter == own.id || filter == HERE || filter.is_empty());
        // A second complete book can win a duplicate even on a local-only page.
        let alone = computers.len() < 2;
        Ok(Self {
            books: (!(here && alone)).then_some(match filter {
                "" => Picked::All,
                _ => Picked::Only(only),
            }),
            computers: if alone { Vec::new() } else { computers },
            here,
        })
    }

    /// Every computer that a page can name, this one first. Empty while there is no other.
    pub(crate) fn computers(&self) -> &[Computer] {
        &self.computers
    }

    pub fn here(&self) -> bool {
        self.here
    }

    /// Adds `computers` to a reply when others are known. Nothing else sets this key.
    pub fn describe(&self, result: &mut Value) {
        if !self.computers.is_empty() {
            result["computers"] = json!(sorted(self.computers.clone()));
        }
    }
}

fn known(paths: &Paths, filter: &str) -> Result<(Vec<Computer>, Option<[u8; 16]>)> {
    let folder = Folder::new(&paths.state)?;
    let mut computers = Vec::new();
    let mut only = None;
    let Some(view) = folder.snapshot()? else {
        return Ok((computers, only));
    };
    let peers = folder
        .local_snapshot()?
        .map(|db| db.peers())
        .transpose()?
        .unwrap_or_default();
    // A copy counts once its derived tables are complete, not with its last row.
    let counted = books::counted(&view.db)?;
    let mut query = view
        .db
        .prepare("SELECT uid,id FROM book WHERE role IN(1,2,3,4) ORDER BY id<>1,uid")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let uid: [u8; 16] = row.get(0)?;
        let book: i64 = row.get(1)?;
        let here = book == 1;
        let complete = counted.iter().any(|counted| counted.id == book);
        let peer = peers.iter().find(|peer| peer.book == uid);
        let id = format!("{:032x}", u128::from_be_bytes(uid));
        let name = computer_name(&view.db, uid, peer, here)?;
        if complete && (filter == id || (filter == HERE && here)) {
            only = Some(uid);
        }
        let updated = peer.and_then(|peer| peer.received);
        let recent = updated.is_some_and(|time| now().saturating_sub(time) <= RECENT);
        computers.push(Computer {
            id,
            name,
            here,
            updated,
            state: match complete {
                false => "incomplete",
                true if here || recent => "current",
                true => "behind",
            },
        });
    }
    Ok((computers, only))
}

/// What `describe` adds to a page, for Settings. Empty while there is no other computer.
pub fn computers(paths: &Paths) -> Result<Vec<Computer>> {
    Ok(sorted(Reach::new(paths, "")?.computers))
}

/// Every computer shows the same order.
fn sorted(mut computers: Vec<Computer>) -> Vec<Computer> {
    computers.sort_by_cached_key(|computer| (computer.name.to_lowercase(), computer.id.clone()));
    computers
}

/// Where one computer of a snapshot stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    /// None while only one computer is known.
    pub computer: Option<Arc<str>>,
    pub generation: i64,
    pub rule: i64,
    pub revision: i64,
}

impl Snapshot {
    pub fn for_page(paths: &Paths, computer: &str) -> Result<Self> {
        Self::open_for(paths, &Reach::new(paths, computer)?)
    }
    pub fn open_for(paths: &Paths, reach: &Reach) -> Result<Self> {
        Self::open_reach(paths, reach, None)
    }
    pub fn open_wide_for(paths: &Paths, reach: &Reach) -> Result<Self> {
        Self::wide(|main| Self::open_reach(paths, reach, main))
    }

    fn open_reach(paths: &Paths, reach: &Reach, main: Option<&Self>) -> Result<Self> {
        let Some(choice) = &reach.books else {
            return Self::open_with(&paths.store(), main);
        };
        let selected = match choice {
            Picked::All => None,
            Picked::Only(only) => Some(only.as_slice()),
        };
        Folder::new(&paths.state)?
            .snapshot()?
            .context("Missing history")?
            .combined_beside(selected, main.map(|main| &main.db))
    }

    /// The computers that count, this one first.
    pub fn moments(&self) -> Result<Vec<Moment>> {
        if let Some(books) = &self.books {
            return Ok(books.moments(&self.db)?.collect());
        }
        Ok(vec![Moment {
            computer: None,
            generation: self.generation,
            rule: books::rule(),
            revision: self.revision,
        }])
    }

    /// The days of a range that changed on a computer after the revision known of it, ascending.
    /// `known` has one revision for each of `moments`.
    pub fn changed_days(&self, days: Range<u32>, known: &[i64]) -> Result<Vec<u32>> {
        let count = match &self.books {
            Some(books) => books.moments(&self.db)?.count(),
            None => 1,
        };
        ensure!(
            count == known.len(),
            "Expected one revision for each computer"
        );
        let mut changed = Vec::new();
        for (place, &known) in known.iter().enumerate() {
            let revisions = self.revisions(place, days.clone())?;
            let later = revisions.into_iter().filter(|(_, now)| *now > known);
            changed.extend(later.map(|(day, _)| day));
        }
        changed.sort_unstable();
        changed.dedup();
        Ok(changed)
    }
}
