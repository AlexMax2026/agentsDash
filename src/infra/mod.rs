pub(crate) mod http;
pub mod natural;
pub mod net;
#[cfg(target_os = "macos")]
pub mod parent;
pub mod paths;
pub(crate) mod platform;
pub(crate) mod program;
pub mod secrets;
pub(crate) mod signal;
pub(crate) mod sockets;


pub fn now() -> i64 {
    let time = chrono::Utc::now().timestamp_millis();
    time
}

/// Expiry summaries add up quarter hours. Every local day starts on one.
pub(crate) const SLOT: i64 = 900_000;

/// SQL for the summary rows whose quarter hour starts within ?1..?2.
pub(crate) fn slots_within() -> String {
    format!("slot>=?1/{SLOT}+(?1%{SLOT}>0) AND slot<?2/{SLOT}+(?2%{SLOT}>0)")
}

pub(crate) fn has_table(db: &rusqlite::Connection, name: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    )
}

pub(crate) fn valid_time_edges(edges: &[i64]) -> bool {
    // Five years of local days, including leap days, plus the exclusive end.
    (2..=5 * 366 + 1).contains(&edges.len()) && edges.windows(2).all(|pair| pair[0] < pair[1])
}
