//! What the user can see in the window. The host passes it on to paired computers, which answer sooner meanwhile.
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Watched {
    /// The window is on screen. Closing and minimizing hide it.
    page: bool,
    /// The session that the Sessions page shows, by its ID in the session list.
    session: Option<String>,
}

impl Watched {
    fn change(&mut self, edit: impl FnOnce(&mut Self)) -> Option<Value> {
        let before = self.message();
        edit(self);
        let after = self.message();
        (after != before).then_some(after)
    }

    /// A hidden window shows no session either.
    fn message(&self) -> Value {
        match &self.session {
            Some(session) if self.page => json!({ "page": true, "session": session }),
            _ => json!({ "page": self.page }),
        }
    }

    pub fn show(&mut self, page: bool) -> Option<Value> {
        self.change(|seen| seen.page = page)
    }

    pub fn open(&mut self, session: Option<String>) -> Option<Value> {
        self.change(|seen| seen.session = session)
    }
}
