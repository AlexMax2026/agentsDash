//! Rules for single events: the search and the content filter.
use super::Scope;
use crate::{
    activity::adapters::APPS,
    history::store::{
        CALL, Kind, LINKED, REQUEST, RESPONSE, Session, TURN,
        link::CLASSES,
        read::{Part, Segment, Snapshot},
        rollup::Counted,
    },
};
use anyhow::Result;
use std::collections::HashSet;

/// The content class and direction that a report counts the bytes of.
pub(super) struct Bytes<'a>(&'a Scope);
impl<'a> Bytes<'a> {
    /// None when the report counts all bytes.
    pub(super) fn new(s: &'a Scope) -> Option<Self> {
        (!s.content.is_empty() || !s.direction.is_empty()).then_some(Self(s))
    }
    pub(super) fn matches(&self, event: &Counted) -> bool {
        let received = event.kind.received();
        (self.0.content.is_empty() || self.0.content == CLASSES[usize::from(event.class)])
            && (self.0.direction.is_empty()
                || self.0.direction == if received { "Received" } else { "Sent" })
    }
}

/// A search term, looked up once in everything that events only refer to by number.
pub(super) struct Search {
    term: String,
    kinds: [bool; Kind::ALL.len()],
    names: HashSet<u32>,
    /// By number: a profile with a matching field besides the model, and one with a matching model.
    profiles: HashSet<u32>,
    models: HashSet<u32>,
    /// Some event can match by its kind, its label or an ID, and sums have none of them.
    single: bool,
}

/// The first words of the IDs that clients and providers make.
const PREFIXES: [&str; 9] = [
    "call", "chatcmpl", "fc", "msg", "req", "resp", "rs", "toolu", "turn",
];

/// Whether a term in lower case can be a part of an ID: digits of a UUID, or letters and digits
/// behind a prefix, as in `toolu_01Ab`. A word of letters alone is a name.
fn like_id(term: &str) -> bool {
    let uuid = |c: char| c.is_ascii_hexdigit() || c == '-';
    let packed = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let first = term.split(['-', '_']).next().unwrap_or_default();
    term.chars().all(uuid)
        || term.chars().all(packed) && !term.chars().all(|c| c.is_ascii_alphabetic())
        || PREFIXES.contains(&first)
}
/// Whether a term is the whole ID of a session.
fn is_session(snapshot: &Snapshot, term: &str) -> Result<bool> {
    for app in APPS {
        if snapshot.find(app, term)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}
impl Search {
    /// None without a term.
    pub(super) fn new(snapshot: &Snapshot, s: &Scope) -> Result<Option<Self>> {
        let term = s.search.trim().to_lowercase();
        if term.is_empty() {
            return Ok(None);
        }
        let mut search = Self {
            kinds: Kind::ALL.map(|kind| found(kind.label(), &term)),
            names: HashSet::new(),
            profiles: HashSet::new(),
            models: HashSet::new(),
            single: like_id(&term) && !is_session(snapshot, &term)?,
            term,
        };
        snapshot.each_name(|id, text| {
            if found(text, &search.term) {
                search.names.insert(id);
            }
        })?;
        let apps: Vec<u32> = APPS
            .into_iter()
            .filter(|app| {
                [app.label(), app.title()]
                    .iter()
                    .any(|name| found(name, &search.term))
            })
            .map(|app| app.number())
            .collect();
        let mut labels = search.names.clone();
        snapshot.each_profile(|id, profile| {
            let fields = [
                profile.project,
                profile.window,
                profile.provider,
                profile.fingerprint,
                profile.requested,
                profile.returned,
                profile.observed,
            ];
            if apps.contains(&profile.app) || fields.iter().any(|name| search.names.contains(name))
            {
                search.profiles.insert(id);
            }
            if search.names.contains(&profile.model) {
                search.models.insert(id);
            }
            for name in fields.iter().chain([&profile.model]) {
                labels.remove(name);
            }
        })?;
        // A name that is in no profile is the label of a tool.
        search.single |= search.kinds.contains(&true) || !labels.is_empty();
        Ok(Some(search))
    }

    /// Whether only the names of an agent, project, model, session, provider or window can match.
    /// Those are the same for all events of a sum.
    pub(super) fn names_only(&self) -> bool {
        !self.single
    }

    pub(super) fn matches_part(&self, snapshot: &Snapshot, part: &Part) -> Result<bool> {
        let known = |id| self.profiles.contains(id) || self.models.contains(id);
        Ok(part.profiles.iter().any(known)
            || self.matches_session(&*snapshot.session(part.session)?))
    }

    pub(super) fn matches_session(&self, session: &Session) -> bool {
        found(&session.thread, &self.term)
    }

    /// Replaces `hits` with whether each event of a segment matches. `text` is a buffer.
    pub(super) fn matches(
        &self,
        snapshot: &Snapshot,
        segment: &Segment,
        text: &mut String,
        hits: &mut Vec<bool>,
    ) -> Result<()> {
        let scan = &segment.scan;
        hits.clear();
        hits.extend((0..scan.len()).map(|at| {
            self.kinds[usize::from(scan.kind[at].number())]
                || self.names.contains(&scan.label[at])
                || self.profiles.contains(&scan.own[at])
                || (scan.profiles(scan.linked[at]).iter()).any(|id| self.models.contains(id))
        }));
        snapshot.texts(segment, text)?;
        // The IDs of a segment include some that the search does not cover.
        if found(text, &self.term)
            && let Some(events) = snapshot.unpack(segment)?
        {
            for (hit, fact) in hits.iter_mut().zip(&events.facts) {
                *hit = *hit
                    || [TURN, REQUEST, RESPONSE, LINKED, CALL]
                        .iter()
                        .any(|&field| found(events.text(fact.refs[field]), &self.term));
            }
        }
        Ok(())
    }
}

/// Whether a text contains a term that is in lower case.
fn found(text: &str, term: &str) -> bool {
    text.to_lowercase().contains(term)
}
