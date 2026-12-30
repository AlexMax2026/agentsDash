use super::*;

// Codex first reported running totals without a response ID. A client that knows response IDs
// reports both, and a resumed session starts with the last total of its previous log.
impl Writer {
    /// A turn has reported its first response, so its counters would count the same usage twice.
    pub fn drop_counters(&mut self, cursor: &Cursor) -> Result<()> {
        let Some(session) = self.find(App::Codex, &cursor.thread)? else {
            return Ok(());
        };
        self.view(session)?;
        let cached = self
            .views
            .get_mut(&session)
            .context("The session was just read")?;
        let turn = cached.view.ids.intern(&cursor.turn);
        let mut counters = Vec::new();
        for fact in cached.view.facts() {
            if fact.kind == Kind::Usage
                && fact.refs[TURN] == turn
                && self
                    .dims
                    .text(&self.db, fact.evidence)?
                    .starts_with(COUNTER)
            {
                counters.push(fact.key);
            }
        }
        for key in counters {
            self.take(session, key)?;
        }
        Ok(())
    }

    /// Links calls and results to responses and removes repeated counters before `put`. False when
    /// the event itself repeats the last counter of an earlier log. `usage_seen` belongs to the log.
    pub fn reconcile(
        &mut self,
        source: &Source,
        cursor: &mut Cursor,
        usage_seen: &mut bool,
        event: &mut Event,
    ) -> Result<bool> {
        match Kind::parse(&event.kind) {
            Some(Kind::Usage) => {
                let first = !std::mem::replace(usage_seen, true);
                if self.restated(source, event, first)? {
                    return Ok(false);
                }
                if !event.response_id.is_empty() {
                    for call in std::mem::take(&mut cursor.pending) {
                        self.link(event, ids::key(&call))?;
                    }
                }
            }
            Some(kind) if kind.is_tool() || kind == Kind::Reply => {
                if event.turn == cursor.turn
                    && !event.turn.is_empty()
                    && event.response_id.is_empty()
                    && cursor.pending.len() < PENDING
                {
                    cursor.pending.push(event.key.clone());
                }
            }
            Some(Kind::ToolResult | Kind::Attachment)
                if !event.call.is_empty() && event.response_id.is_empty() =>
            {
                self.follow_call(event)?;
            }
            _ => {}
        }
        Ok(true)
    }

    /// Whether `event` is the first counter of its log and repeats one that another log of the
    /// session has. When the other log is the resumed one, its first counter is removed instead.
    fn restated(&mut self, source: &Source, event: &Event, first: bool) -> Result<bool> {
        let Some(session) = self.find(source.app, &event.thread)? else {
            return Ok(false);
        };
        // Every number except `write`, which Codex does not report.
        let numbers = |u: &Usage| [u.total, u.input, u.output, u.read, u.reasoning];
        let view = self.view(session)?;
        let same = view.facts().iter().filter(|fact| {
            let usage = fact.usage.as_deref();
            fact.file != source.file && usage.is_some_and(|u| numbers(u) == numbers(&event.usage))
        });
        let mut same: Vec<Fact> = same.cloned().collect();
        for file in same.iter().map(|fact| fact.file).collect::<HashSet<_>>() {
            if self.state(file)?.outdated {
                same.retain(|fact| fact.file != file);
            }
        }
        if first && event.response_id.is_empty() && same.iter().any(|f| f.time <= event.time) {
            return Ok(true);
        }
        let view = self.view(session)?;
        let repeated: Vec<u64> = same
            .iter()
            .filter(|fact| fact.time >= event.time && fact.refs[RESPONSE] == 0)
            .filter(|fact| view.first_usage(fact))
            .map(|fact| fact.key)
            .collect();
        for key in repeated {
            self.take(session, key)?;
        }
        Ok(false)
    }

    /// The call `key` was made by the response `event`, and so were the results it has already.
    fn link(&mut self, event: &Event, key: u64) -> Result<()> {
        let Some(session) = self.find(App::Codex, &event.thread)? else {
            return Ok(());
        };
        let from_usage = self
            .dims
            .name(&self.db, "Inferred from next usage in turn")?;
        let from_call = self.dims.name(&self.db, FROM_CALL)?;
        let view = self.view(session)?;
        let turn = view.ids.intern(&event.turn);
        let response = view.ids.intern(&event.response_id);
        let Some(call) = view.get(key) else {
            return Ok(());
        };
        if call.refs[TURN] != turn || call.refs[LINKED] != 0 {
            return Ok(());
        }
        let call = call.refs[CALL];
        view.edit(key, |fact| {
            fact.refs[LINKED] = response;
            fact.evidence = from_usage;
        });
        // Fast tools can finish before the usage of their response is written.
        if call != 0 {
            for result in view.open_results(turn, call) {
                view.edit(result, |fact| {
                    fact.refs[LINKED] = response;
                    fact.evidence = from_call;
                });
            }
        }
        Ok(())
    }

    /// A result belongs to the response of its call, when the turn has only one with this ID.
    fn follow_call(&mut self, event: &mut Event) -> Result<()> {
        let Some(session) = self.find(App::Codex, &event.thread)? else {
            return Ok(());
        };
        let view = self.view(session)?;
        let turn = view.ids.intern(&event.turn);
        let call = view.ids.intern(&event.call);
        if let Some(call) = view.single_call(turn, call) {
            let response = match call.refs[RESPONSE] {
                0 => call.refs[LINKED],
                response => response,
            };
            if response != 0 {
                event.linked_response = view.ids.get(response).into();
                event.evidence = FROM_CALL.into();
            }
        }
        Ok(())
    }
}
const FROM_CALL: &str = "Call ID · inferred response";
