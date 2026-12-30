//! Finds the logs of each app and feeds what is new in them to the store.
mod agy;
mod indexer;
mod sources;
mod watchlist;

use super::adapters::{App, Event};
use crate::infra::paths::Paths;
pub(super) use agy::{
    Request as AgyRequest, answered as agy_answered, failure as agy_failure, query,
    step_of as agy_step, workspace as agy_workspace,
};
use anyhow::Result;
pub use indexer::{Count, Health, Indexer, Inventory, is_passing, survey};
use serde_json::Value;
pub use watchlist::{OPEN, RECENT, Watchlist};

/// Optional archive of the visible text. The caller keeps it from log to log.
pub trait Archive {
    /// Asked before each log, because the user can switch the archive at any time. False when
    /// nothing has to be kept.
    fn ready(&mut self, paths: &Paths) -> Result<bool>;
    fn record(&self, paths: &Paths, app: App, event: &Event, row: &Value) -> Result<()>;
}
