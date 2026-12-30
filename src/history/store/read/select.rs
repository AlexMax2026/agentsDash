use super::Snapshot;
use crate::{activity::adapters::APPS, history::store::Profile};
use anyhow::Result;
use std::collections::HashSet;

/// Empty fields do not filter.
#[derive(Clone, Copy, Debug, Default)]
pub struct Filter<'a> {
    pub app: &'a str,
    pub project: &'a str,
    pub model: &'a str,
    pub window: &'a str,
    /// A thread ID. Without an app it can name one session of each.
    pub thread: &'a str,
    /// With a thread, also every session below it, see `Snapshot::family`.
    pub family: bool,
    /// Model evidence: app, requested, returned, observed, version, fingerprint and provider. Here an
    /// empty text means that the client did not report it.
    pub evidence: Option<[&'a str; 7]>,
}

/// A filter as profile and session numbers. Made once per query by `Snapshot::select`.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// By profile number. None selects every profile.
    profiles: Option<Vec<bool>>,
    sessions: Option<Vec<u32>>,
}
impl Selection {
    pub fn only(sessions: Vec<u32>) -> Self {
        Self {
            profiles: None,
            sessions: Some(sessions),
        }
    }
    pub fn has(&self, profile: u32) -> bool {
        match &self.profiles {
            Some(selected) => selected.get(profile as usize).copied().unwrap_or(false),
            None => true,
        }
    }
    /// The chosen sessions. None for all of them.
    pub fn sessions(&self) -> Option<&[u32]> {
        self.sessions.as_deref()
    }
}

/// The part of a `Profile` that `Filter::evidence` compares, in its order.
pub fn evidence(profile: &Profile) -> [u32; 7] {
    [
        profile.app,
        profile.requested,
        profile.returned,
        profile.observed,
        profile.version,
        profile.fingerprint,
        profile.provider,
    ]
}

impl Snapshot {
    /// Any text that the store does not know selects nothing.
    pub fn select(&self, filter: &Filter) -> Result<Selection> {
        Ok(Selection {
            profiles: self.select_profiles(filter)?,
            sessions: self.select_sessions(filter)?,
        })
    }

    fn select_profiles(&self, filter: &Filter) -> Result<Option<Vec<bool>>> {
        let app = |label: &str| {
            let app = APPS.into_iter().find(|app| app.label() == label);
            app.map(|app| app.number())
        };
        // Outer None: no filter. Inner None: a text that no event has.
        let name = |text: &str| -> Result<Option<Option<u32>>> {
            (!text.is_empty()).then(|| self.number(text)).transpose()
        };
        let wanted = [
            (!filter.app.is_empty()).then(|| app(filter.app)),
            name(filter.project)?,
            name(filter.model)?,
            name(filter.window)?,
        ];
        let mut signal = None;
        if let Some(texts) = filter.evidence {
            let mut numbers = [app(texts[0]); 7];
            for (number, text) in numbers.iter_mut().zip(texts).skip(1) {
                *number = self.number(text)?;
            }
            signal = Some(numbers);
        }
        if wanted.iter().all(Option::is_none) && signal.is_none() {
            return Ok(None);
        }
        let mut selected = Vec::new();
        self.each_profile(|id, profile| {
            let fields = [profile.app, profile.project, profile.model, profile.window];
            let fits = (wanted.iter().zip(fields))
                .all(|(wanted, field)| wanted.is_none_or(|wanted| wanted == Some(field)))
                && signal.is_none_or(|signal| signal == evidence(profile).map(Some));
            selected.resize(id as usize + 1, false);
            selected[id as usize] = fits;
        })?;
        Ok(Some(selected))
    }

    fn select_sessions(&self, filter: &Filter) -> Result<Option<Vec<u32>>> {
        if filter.thread.is_empty() {
            return Ok(None);
        }
        let mut sessions = Vec::new();
        for app in APPS {
            if filter.app.is_empty() || filter.app == app.label() {
                sessions.extend(self.find(app, filter.thread)?);
            }
        }
        if filter.family {
            let mut counted = HashSet::new();
            let named = std::mem::take(&mut sessions);
            for session in named {
                sessions.extend(self.family(session, &mut counted)?);
            }
        }
        Ok(Some(sessions))
    }
}
