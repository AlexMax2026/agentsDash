//! Paired computers respond faster while the window is visible.
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Watched {
    page: bool,
    session: Option<String>,
}

impl Watched {
    fn change(&mut self, edit: impl FnOnce(&mut Self)) -> Option<Value> {
        let before = self.message();
        edit(self);
        let after = self.message();
        (after != before).then_some(after)
    }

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
