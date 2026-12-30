//! Explicit pairing and authenticated connections. The host owns the listener lifetime.
mod call;
mod code;
mod key;
mod pair;
mod serve;

pub use crate::infra::net::addresses;
pub use call::{Client, Reason, Unreachable, Unsupported, connect};
pub use code::check_code;
pub use key::{Key, fingerprint, raw};
pub use pair::{Invitation, Pending, pair};
pub use serve::{Access, Handler, Removal, Server, accept, listen, listen_on};

pub const MAX_FRAME: usize = crate::infra::http::LIMIT;
