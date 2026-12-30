use super::*;
use crate::history::facts::{Damaged, damage::blame};

impl Writer {
    pub(super) fn flush(&mut self) -> Result<()> {
        let mut changed: Vec<u32> = self
            .views
            .iter()
            .filter(|(_, cached)| cached.view.is_dirty())
            .map(|(&id, _)| id)
            .collect();
        changed.sort_unstable();
        let mut days = BTreeSet::new();
        for id in changed {
            self.save(id, &mut days)?;
        }
        self.profiles()?;

        self.journal
            .record_keys(&self.db, std::mem::take(&mut self.batch.owners))?;

        if !days.is_empty() {
            let revision = meta::int(&self.db, "revision")?.unwrap_or(0) + 1;
            meta::set_int(&self.db, "revision", revision)?;
            let mut save = self
                .db
                .prepare_cached("INSERT OR REPLACE INTO day(day,revision) VALUES(?,?)")?;
            for day in days {
                save.execute(params![day, revision])?;
            }
        }
        Ok(())
    }

    fn save(&mut self, id: u32, days: &mut BTreeSet<u32>) -> Result<()> {
        let view = &mut self
            .views
            .get_mut(&id)
            .context("The session is in use")?
            .view;
        view.sort();
        self.journal.append(&self.db, view)?;
        let app = view.session.app;
        let ids = view.ids.len();
        for place in link::attribute(
            app,
            view.facts_mut(),
            ids,
            &mut self.dims.profiles(&self.db),
        )? {
            view.touch(place);
        }

        let changed: Vec<u32> = view.days().collect();
        let preview: Option<i64> = self
            .db
            .prepare_cached("SELECT max(id) FROM pending WHERE book=1 AND session=?")?
            .query_row([id], |r| r.get(0))?;
        for (&day, number) in preview
            .iter()
            .flat_map(|n| changed.iter().map(move |day| (day, n)))
        {
            for start in view.cut(day) {
                let row = event(day, id, start)?;
                let facts = view.members(day, start);
                if facts.is_empty() {
                    drop(facts);
                    self.db
                        .prepare_cached(
                            "INSERT OR REPLACE INTO preview_event(id,n,number) VALUES(?,0,?)",
                        )?
                        .execute(params![row, number])?;
                    view.drop_segment(day, start);
                    continue;
                }
                let id = EventId {
                    day,
                    session: id,
                    seq: start,
                };
                let packed =
                    segment::encode(&mut self.packer, &view.session, id, &facts, &view.ids)?;
                let (first, last, len) = (
                    facts[0].time,
                    facts[facts.len() - 1].time,
                    facts.len() as i64,
                );
                self.db
                    .prepare_cached("INSERT OR REPLACE INTO preview_event VALUES(?,?,?,?,?,?,?)")?
                    .execute(params![
                        row,
                        first,
                        last,
                        len,
                        packed.core,
                        packed.refs,
                        number
                    ])?;
                if let Some(stats) = &mut self.stats {
                    stats.segments += 1;
                }
            }
            if view.keeps(day) {
                continue;
            }
            let facts = view.day(day);
            let id = EventId {
                day,
                session: id,
                seq: 0,
            };
            let row = id.pack()?;
            let data = (!facts.is_empty())
                .then(|| rollup::encode(id, &rollup::compute(facts)))
                .transpose()?;
            self.db
                .prepare_cached("INSERT OR REPLACE INTO preview_sum VALUES(?,?,?)")?
                .execute(params![row, data, number])?;
        }
        days.extend(changed);

        let (first, last, outcome) = match view.facts() {
            [] => (0, 0, 0),
            [only] => (only.time, only.time, link::outcome(only)),
            [first, .., last] => (first.time, last.time, link::outcome(last)),
        };
        let (first, last) = match view.span() {
            Some(span) if view.facts().is_empty() => span,
            Some((from, to)) => (first.min(from), last.max(to)),
            None => (first, last),
        };
        if view.facts().is_empty() {
            // As before its first event, so that no reader takes it for a session.
            view.session.next = 0;
        }
        view.session.first = first;
        view.session.last = last;
        view.session.outcome = outcome;
        view.clean();
        self.dims.save(&self.db, &view.session)
    }

    /// Keeps `profile.first` at the earliest event that carries the profile itself.
    fn profiles(&mut self) -> Result<()> {
        for (profile, time) in std::mem::take(&mut self.batch.seen) {
            self.dims.seen(&self.db, profile, time)?;
        }
        let mut raised = false;
        for (profile, time) in std::mem::take(&mut self.batch.unseen) {
            let first: Option<i64> = self
                .db
                .prepare_cached("SELECT first FROM profile WHERE id=?")?
                .query_row([profile], |r| r.get(0))?;
            if first == Some(time) {
                let first = self.earliest(profile, ids::day(time)?)?;
                self.db
                    .prepare_cached("UPDATE profile SET first=? WHERE id=?")?
                    .execute(params![first, profile])?;
                raised = true;
            }
        }
        if raised {
            // `Dims::seen` compares with the value it remembers.
            self.dims.clear();
        }
        Ok(())
    }

    fn earliest(&mut self, profile: u32, day: u32) -> Result<Option<i64>> {
        let want = Want {
            own: true,
            ..Default::default()
        };
        let mut first: Option<(u32, i64)> = None;
        let mut select = self
            .db
            .prepare_cached("SELECT id,t0,core FROM segment WHERE id>=? ORDER BY id")?;
        let mut rows = select.query([event(day, 0, 0)?])?;
        while let Some(row) = rows.next()? {
            let id = EventId::unpack(row.get(0)?)?;
            let day = id.day;
            if first.is_some_and(|(found, _)| found < day) {
                break;
            }
            let start: i64 = row.get(1)?;
            if first.is_some_and(|(_, time)| time <= start) {
                continue;
            }
            let core = row.get_ref(2)?.as_blob()?;
            let read = self.scan.read(&mut self.unpacker, id, core, want);
            blame(read, Damaged::Session(id.session))?;
            let own = self.scan.own.iter().position(|&own| own == profile);
            if let Some(row) = own {
                let time = self.scan.time[row];
                first = Some((day, first.map_or(time, |(_, other)| other.min(time))));
            }
        }
        Ok(first.map(|(_, time)| time))
    }
}
