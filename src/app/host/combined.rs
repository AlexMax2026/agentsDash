//! The sessions of every computer, as the resident process knows them. It alone hears from
//! the other ones, so the badge, the island and every page ask here. A computer never passes on what a
//! third one said.
use super::*;
use crate::{
    activity::reports::{LiveComputer, Now},
    app::connection::{Service, live::Heard},
    history::local::Id,
};

#[derive(Deserialize)]
struct Peer {
    id: Id,
    book: Id,
    name: String,
    received: Option<i64>,
    problem: Option<String>,
}

impl Host {
    pub(super) fn linked(&self) -> Option<Arc<Service>> {
        let service = self.connection.lock();
        service.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Current sessions on one computer, or all when the selection is empty. None before the history is open.
    pub(super) fn now(&self, computer: &str) -> Result<Option<Now>> {
        let state = self.core().state.connection.clone();
        let Some(state) = state.filter(|state| state.get("own").is_some()) else {
            return Ok(None);
        };
        let heard = self.linked().map(|service| service.live().heard(now()));
        let mut now = combine(&state, self.sessions.own(), heard.unwrap_or_default())?;
        select_computer(&mut now, computer);
        now.settle(&marks(&self.paths)?);
        Ok(Some(now))
    }
}

fn select_computer(now: &mut Now, computer: &str) {
    // A newer copy on another computer must not displace the selected computer's status.
    now.computers.retain(|source| match computer {
        "" => true,
        "here" => source.here,
        id => source.id == id,
    });
}

fn hex(id: Id) -> String {
    format!("{:032x}", u128::from_be_bytes(id))
}

fn combine(state: &Value, own: LiveComputer, mut heard: Vec<Heard>) -> Result<Now> {
    let mut computers = vec![LiveComputer {
        id: hex(serde_json::from_value(state["own"].clone())?),
        name: state["name"]
            .as_str()
            .context("Missing system hostname")?
            .into(),
        here: true,
        state: "current".into(),
        ..own
    }];
    for peer in state["peers"].as_array().into_iter().flatten() {
        let peer: Peer = serde_json::from_value(peer.clone())?;
        let mut computer = LiveComputer {
            id: hex(peer.book),
            name: peer.name,
            state: match peer.problem {
                Some(_) => "behind",
                None => "current",
            }
            .into(),
            updated: peer.received,
            stale: true,
            ..LiveComputer::default()
        };
        if let Some(at) = heard.iter().position(|heard| heard.peer == peer.id) {
            let heard = heard.swap_remove(at);
            computer.as_of = Some(heard.as_of);
            (computer.stale, computer.closed) = (heard.stale, heard.closed);
            computer.shift = heard.shift;
            computer.sessions = heard.sessions;
        }
        computers.push(computer);
    }
    Ok(Now {
        live_words: state["liveWords"] == true,
        computers,
    })
}
