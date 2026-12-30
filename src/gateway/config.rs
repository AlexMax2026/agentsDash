use super::storage::prune;
use crate::infra::now;
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(super) const CLIENTS: [&str; 3] = ["Codex", "Claude Code", "agy"];
pub(crate) const ROUTES: [&str; 3] = ["codex", "claude", "agy"];
const HOSTS: [&str; 3] = [
    "api.openai.com",
    "api.anthropic.com",
    "generativelanguage.googleapis.com",
];

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    pub app: String,
    pub direction: String,
    pub model: String,
    pub session: String,
    pub project: String,
    pub keyword: String,
    pub action: String,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub enabled: bool,
    pub port: u16,
    pub dev: bool,
    pub timeout: u32,
    pub days: u32,
    pub limit_mb: u32,
    pub rules: Vec<Rule>,
    pub origins: [String; 3],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 17459,
            dev: false,
            timeout: 60,
            days: 7,
            limit_mb: 512,
            rules: Vec::new(),
            origins: HOSTS.map(|h| format!("https://{h}")),
        }
    }
}
impl Config {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.port > 1023
                && (1..=300).contains(&self.timeout)
                && (1..=3650).contains(&self.days)
                && (1..=102400).contains(&self.limit_mb)
                && self.rules.len() <= 100,
            "Invalid capture limits"
        );
        for r in &self.rules {
            ensure!(
                (r.app.is_empty() || CLIENTS.contains(&r.app.as_str()))
                    && matches!(r.direction.as_str(), "Up" | "Down" | "Both")
                    && matches!(r.action.as_str(), "Block" | "Ask")
                    && r.keyword.len() <= 2048,
                "Invalid policy"
            );
        }
        for origin in &self.origins {
            let u = url::Url::parse(origin)?;
            ensure!(
                u.host_str().is_some()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.query().is_none()
                    && u.fragment().is_none()
                    && u.path() == "/"
                    && (u.scheme() == "https"
                        || (u.scheme() == "http"
                            && u.host_str() == Some("127.0.0.1")
                            && u.port_or_known_default() != Some(self.port))),
                "Use a provider HTTPS origin or a local test server"
            );
        }
        Ok(())
    }
}

pub(crate) fn load(db: &Connection) -> Result<Config> {
    let v: Option<String> = db
        .query_row("SELECT data FROM settings WHERE id=1", [], |r| r.get(0))
        .optional()?;
    let c = if let Some(v) = v {
        serde_json::from_str(&v)?
    } else {
        Config::default()
    };
    c.validate()?;
    Ok(c)
}

pub(super) fn save(db: &Connection, raw: Value) -> Result<Config> {
    let next: Config = serde_json::from_value(raw)?;
    next.validate()?;
    let old = load(db)?;
    let tx = db.unchecked_transaction()?;
    if next.dev != old.dev {
        tx.execute(
            "INSERT OR REPLACE INTO epochs VALUES(1,?)",
            [if next.dev { now() } else { 0 }],
        )?;
    }
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES(1,?)",
        [serde_json::to_string(&next)?],
    )?;
    tx.commit()?;
    prune(db, &next, false)?;
    Ok(next)
}
