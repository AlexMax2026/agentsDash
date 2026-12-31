//! Only public release metadata is fetched. Both desktops open downloads in the user's browser.
use crate::infra::{http, now, platform, secrets};
use anyhow::{Context, Result, anyhow, bail, ensure};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, body::Bytes};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::ErrorKind,
    path::Path,
    time::Duration,
};
use tokio::{net::TcpStream, time::timeout};
use tokio_native_tls::{TlsConnector, native_tls};

const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/AlexMax2026/agentsDash/releases";
const DAY: i64 = 24 * 60 * 60;
const EDITIONS: [&str; 3] = ["modern", "classic", "windows"];

fn asset_name(edition: &str, version: &str) -> String {
    match edition {
        "modern" => format!("agentsDash-{version}-macOS-arm64-Modern.dmg"),
        "classic" => format!("agentsDash-{version}-macOS-arm64-Classic.dmg"),
        "windows" => format!("agentsDash_{version}_x64-setup.exe"),
        _ => unreachable!("validated edition"),
    }
}

fn stable(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        *number = part.parse().ok()?;
        if part != number.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(numbers)
}

fn summary(body: &str) -> String {
    let mut text = String::new();
    for line in body
        .lines()
        .map(str::trim)
        .skip_while(|s| s.is_empty() || s.starts_with('#'))
    {
        if line.is_empty() || line.starts_with('#') {
            break;
        }
        // The public changelog leads with a plain paragraph. Keep markup and links out of the preview.
        if line.contains(['<', '>', '[', ']']) || line.contains("://") {
            return String::new();
        }
        for word in line.split_whitespace() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.extend(
                word.chars()
                    .filter(|c| !c.is_control() && !matches!(c, '*' | '`')),
            );
        }
    }
    if let Some((end, _)) = text.char_indices().nth(240) {
        text.truncate(end);
        text.push('…');
    }
    text
}

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
}

#[derive(Serialize, Deserialize)]
struct Release {
    version: String,
    notes: String,
    sizes: BTreeMap<String, u64>,
}

impl Release {
    fn parse(data: &[u8], edition: &str) -> Result<Option<Self>> {
        let metadata: Metadata = serde_json::from_slice(data)?;
        ensure!(
            !metadata.draft && !metadata.prerelease,
            "Unpublished or prerelease version"
        );
        let version = metadata
            .tag_name
            .strip_prefix('v')
            .context("Invalid release tag")?;
        if stable(version).context("Invalid release version")?
            <= stable(INSTALLED).context("Invalid installed version")?
        {
            return Ok(None);
        }
        let mut sizes = BTreeMap::new();
        for target in EDITIONS {
            let name = asset_name(target, version);
            let mut matches = metadata.assets.iter().filter(|a| a.name == name);
            if let Some(asset) = matches.next()
                && asset.state == "uploaded"
                && asset.size > 0
                && matches.next().is_none()
            {
                sizes.insert(name, asset.size);
            }
        }
        ensure!(
            sizes.contains_key(&asset_name(edition, version)),
            "Missing release asset"
        );
        Ok(Some(Self {
            version: version.to_owned(),
            notes: summary(metadata.body.as_deref().unwrap_or_default()),
            sizes,
        }))
    }

    fn view(&self, edition: &str) -> Option<Value> {
        // Recheck cached versions after an upgrade. Never open URLs supplied by metadata or cache.
        let version = &self.version;
        if stable(version)? <= stable(INSTALLED)? {
            return None;
        }
        let name = asset_name(edition, version);
        let size = self.sizes.get(&name).filter(|&&n| n > 0)?;
        Some(json!({
            "version": version, "notes": self.notes, "size": size,
            "notesUrl": format!("{RELEASES}/tag/v{version}"),
            "downloadUrl": format!("{RELEASES}/download/v{version}/{name}")
        }))
    }
}

async fn latest() -> Result<Bytes> {
    const HOST: &str = "api.github.com";
    let request = Request::get("/repos/AlexMax2026/agentsDash/releases/latest")
        .header("host", HOST)
        .header("accept", "application/vnd.github+json")
        .header("accept-encoding", "identity")
        .header("user-agent", "agentsDash")
        .header("connection", "close")
        .body(Full::<Bytes>::default())?;
    let tls = TlsConnector::from(native_tls::TlsConnector::new()?);
    let socket = TcpStream::connect((HOST, 443)).await?;
    let response = http::send(tls.connect(HOST, socket).await?, request).await?;
    ensure!(
        response.status() == 200,
        "HTTP {}",
        response.status().as_u16()
    );
    let body = Limited::new(response.into_body(), 512 * 1024)
        .collect()
        .await;
    Ok(body.map_err(|error| anyhow!("{error}"))?.to_bytes())
}

fn fetch() -> Result<Bytes> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(async { timeout(Duration::from_secs(12), latest()).await });
    // A system DNS lookup can outlive the async timeout.
    runtime.shutdown_background();
    result?
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    disabled: bool,
    checked_at: Option<i64>,
    due_at: Option<i64>,
    attempts: u64,
    failed: bool,
    ignored: Option<String>,
    release: Option<Release>,
}

impl State {
    fn read(path: &Path) -> Result<Self> {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            metadata => {
                let info = metadata?;
                ensure!(
                    info.is_file() && !platform::linked(&info) && info.len() <= 16 * 1024,
                    "Invalid update state"
                );
            }
        }
        Ok(serde_json::from_reader(File::open(path)?)?)
    }

    fn next(&self, time: i64) -> Option<i64> {
        if self.disabled {
            return None;
        }
        // A clock correction can put the last attempt in the future. Start a new day from now.
        match (self.checked_at, self.due_at) {
            (Some(checked), Some(due))
                if checked <= time && checked.checked_add(DAY) == Some(due) =>
            {
                Some(due.saturating_sub(time).max(0))
            }
            _ => Some(0),
        }
    }

    fn view(&self, edition: &str, time: i64) -> Value {
        let release = self.release.as_ref().and_then(|r| r.view(edition));
        let ignored = self
            .ignored
            .as_ref()
            .is_some_and(|v| release.as_ref().is_some_and(|r| r["version"] == *v));
        json!({
            "installed": INSTALLED, "daily": !self.disabled, "checkedAt": self.checked_at,
            "nextCheckIn": self.next(time), "failed": self.failed, "ignored": ignored, "release": release
        })
    }
}

pub(super) fn command(dir: &Path, args: &[String]) -> Result<Value> {
    run(dir, args, || now() / 1000, fetch)
}

fn run(
    dir: &Path,
    args: &[String],
    clock: impl Fn() -> i64,
    request: impl FnOnce() -> Result<Bytes>,
) -> Result<Value> {
    let [edition, action, rest @ ..] = args else {
        bail!("Missing update edition or action")
    };
    let edition = edition.as_str();
    ensure!(EDITIONS.contains(&edition), "Unknown update edition");
    ensure!(
        rest.len() == usize::from(action == "ignore"),
        "Only ignore requires a version"
    );
    let file = dir.join("software-update.json");
    let prior = State::read(&file)?;
    if action == "status" || (action == "auto" && prior.next(clock()) != Some(0)) {
        return Ok(prior.view(edition, clock()));
    }

    // One lock spans the fetch and atomic replacement across CLI processes and desktop threads.
    // Readers can always return the last complete snapshot without waiting on the network.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("software-update.lock"))?;
    lock.lock()?;
    let mut state = State::read(&file)?;
    match action.as_str() {
        "auto" | "check" => {
            if state.attempts != prior.attempts
                || (action == "auto" && state.next(clock()) != Some(0))
            {
                return Ok(state.view(edition, clock()));
            }
            let result = request().and_then(|body| Release::parse(&body, edition));
            state.failed = result.is_err();
            if let Ok(release) = result {
                state.release = release;
            }
            let time = clock();
            state.checked_at = Some(time);
            state.due_at = Some(time + DAY);
            state.attempts = state.attempts.wrapping_add(1);
        }
        "enable" => {
            state.disabled = false;
            state.due_at = None;
        }
        "disable" => state.disabled = true,
        "ignore" => {
            ensure!(
                state.view(edition, clock())["release"]["version"] == rest[0],
                "Release has changed"
            );
            state.ignored = Some(rest[0].clone());
        }
        "restore" => state.ignored = None,
        _ => bail!("Unknown update action"),
    }
    secrets::stage_private(&file, &serde_json::to_vec(&state)?)?.persist(&file)?;
    Ok(state.view(edition, clock()))
}
