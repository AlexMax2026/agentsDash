//! The history: every event and record of this computer, and complete copies of others.
pub(crate) mod backup;
pub(crate) mod derive;
pub mod facts;
mod folder;
pub mod follow;
pub mod local;
pub(crate) mod mend;
mod open;
pub mod personal;
pub mod prices;
pub(crate) mod read;
pub mod service;
pub mod store;
pub(crate) mod traffic;
pub mod write;
pub use folder::{Folder, History, Snapshot};
pub(crate) use folder::{Lease, memory};
pub(crate) use open::open_with;
pub use open::{open, uid};

pub const READER: i64 = 7;
pub const BLOCK: usize = 512;
