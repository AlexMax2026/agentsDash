use super::*;
use crate::infra::program::{Program, run};
use std::{fs, path::Path, process::Command, thread, time::Instant};

// Codex features that add tools, memory or instructions to a prompt. Codex
// rejects names it does not know, so only those a version lists are turned off.
const CODEX_FEATURES: [&str; 24] = [
    "apps",
    "browser_use",
    "code_mode_host",
    "computer_use",
    "defer_async_user_messaging",
    "goals",
    "hooks",
    "image_generation",
    "in_app_browser",
    "memories",
    "model_catalog_in_context",
    "model_catalog_lookup",
    "multi_agent",
    "multi_agent_v2",
    "plugins",
    "remote_plugin",
    "shell_snapshot",
    "shell_tool",
    "skill_mcp_dependency_install",
    "sleep_tool",
    "tool_suggest",
    "unified_exec",
    "view_image",
    "workspace_dependencies",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Client {
    Claude,
    Codex,
}

impl Client {
    pub const ALL: [Client; 2] = [Client::Claude, Client::Codex];

    pub fn from_entry(entry: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.entry() == entry)
    }
    pub fn entry(self) -> &'static str {
        match self {
            Client::Claude => "Claude Code",
            Client::Codex => "Codex CLI",
        }
    }
    /// Input tokens a client adds to every prompt, rounded up from measured calls.
    pub const OVERHEAD: u64 = 1000;

    /// The settings a live run cannot choose, because the client decides them.
    pub fn fill(self, c: &mut Config, version: String) {
        let (provider, protocol) = match self {
            Client::Claude => ("Anthropic", "Messages"),
            Client::Codex => ("OpenAI", "Responses"),
        };
        c.provider = provider.into();
        c.protocol = protocol.into();
        c.origin.clear();
        c.context = "Fixed".into();
        c.tools = "None".into();
        c.client = version;
    }
    fn programs(self, paths: &Paths) -> impl Iterator<Item = Program> {
        let name = match self {
            Client::Claude => "claude",
            Client::Codex => "codex",
        };
        Program::installed(paths, name)
    }
    /// The models to offer. Codex keeps its own list. Claude Code has none, so the
    /// public bank is extended with the Claude names already seen in local activity.
    fn models(self, home: &Path, seen: impl Iterator<Item = String>) -> Vec<String> {
        match self {
            Client::Claude => {
                let mut ids = dubias::claude_ids();
                for id in seen {
                    let listed = dubias::public_id(&id).is_some() || ids.contains(&id);
                    if id.starts_with("claude-") && deck::model_id(&id) && !listed {
                        ids.push(id);
                    }
                }
                let version = |id: &String| -> Vec<u32> {
                    id.split('-').filter_map(|part| part.parse().ok()).collect()
                };
                ids.sort_by(|a, b| version(b).cmp(&version(a)).then_with(|| a.cmp(b)));
                ids
            }
            Client::Codex => codex_models(home)
                .iter()
                .filter(|m| m["visibility"] == "list")
                .filter_map(|m| m["slug"].as_str().map(str::to_owned))
                .filter(|id| deck::model_id(id))
                .collect(),
        }
    }
}

/// The models Codex last offered to this account, each with its own settings.
fn codex_models(home: &Path) -> Vec<Value> {
    fs::read(home.join(".codex/models_cache.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .and_then(|mut cache| match cache["models"].take() {
            Value::Array(models) => Some(models),
            _ => None,
        })
        .unwrap_or_default()
}

pub(super) fn list(paths: &Paths, q: &Value) -> Value {
    let row = |client: Client| {
        let seen = q["seen"].as_array().into_iter().flatten();
        let seen = seen.filter_map(|m| m.as_str().map(str::to_owned));
        json!({
            "entry": client.entry(),
            "version": Installed::find(client, paths).ok().map(|i| i.version),
            "models": client
                .models(&paths.home, seen)
                .iter()
                .map(|id| json!({"id":id,"public":dubias::public_id(id).is_some()}))
                .collect::<Vec<_>>(),
        })
    };
    // The first start of a client after an update can take seconds.
    let clients: Vec<Value> = thread::scope(|scope| {
        Client::ALL
            .map(|client| scope.spawn(move || row(client)))
            .into_iter()
            .filter_map(|check| check.join().ok())
            .collect()
    });
    json!({ "clients": clients })
}

pub(super) struct Installed {
    pub client: Client,
    pub version: String,
    program: Program,
}

struct Reply {
    body: Value,
    first_ms: Option<u64>,
    isolated: bool,
}

/// An HTTP status, when the client reported one, and the state to show.
type Failure = (u16, &'static str);

impl Installed {
    pub fn find(client: Client, paths: &Paths) -> Result<Self> {
        client
            .programs(paths)
            .find_map(|program| {
                let mut cmd = program.command();
                cmd.arg("--version").current_dir(&paths.state);
                let out = run(cmd, "", Duration::from_secs(10)).ok()??;
                let version = out
                    .text
                    .split_whitespace()
                    .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
                    .filter(|word| deck::safe(word))?
                    .to_owned();
                Some(Self {
                    client,
                    version,
                    program,
                })
            })
            .with_context(|| {
                format!(
                    "{} was not found. Install it and sign in, then try again.",
                    client.entry()
                )
            })
    }

    fn claude(&self, c: &Config) -> Command {
        let mut cmd = self.program.command();
        cmd.env("CLAUDE_CODE_MAX_RETRIES", "0")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .args(["-p", "--model", &c.model, "--effort", &c.effort])
            .args([
                "--system-prompt",
                "",
                "--tools",
                "",
                "--setting-sources",
                "",
            ])
            .args(["--strict-mcp-config", "--disable-slash-commands"])
            .args(["--no-session-persistence", "--no-chrome"])
            .args(["--output-format", "stream-json", "--verbose"]);
        cmd
    }

    fn codex(&self, c: &Config, root: &Path, work: &Path) -> Result<Command> {
        let mut features = self.program.command();
        features.args(["features", "list"]).current_dir(work);
        let known = run(features, "", Duration::from_secs(20))?
            .context("Codex did not list its features")?
            .text;
        // Codex refuses an empty file and would otherwise send its long default.
        let instructions = root.join("instructions.md");
        fs::write(&instructions, "Answer the user directly.")?;

        // Codex adds the user's own instructions to every prompt and has no switch for them.
        let home = self.program.home();
        let own = ["AGENTS.md", "AGENTS.override.md"].map(|name| home.join(".codex").join(name));
        let mut cmd = self.program.command_without(&own)?;
        cmd.args(["exec", "--json", "--ephemeral", "--skip-git-repo-check"])
            .args(["--ignore-user-config", "--ignore-rules", "--no-subagents"])
            .args(["-s", "read-only", "--color", "never", "-m", &c.model])
            .arg("-C")
            .arg(work);
        for name in known.lines().filter_map(|l| l.split_whitespace().next()) {
            if CODEX_FEATURES.contains(&name) {
                cmd.args(["--disable", name]);
            }
        }
        for (key, value) in [
            ("approval_policy", json!("never")),
            ("model_reasoning_effort", json!(c.effort)),
            ("model_instructions_file", json!(instructions)),
            ("include_permissions_instructions", json!(false)),
            ("include_environment_context", json!(false)),
            ("include_apps_instructions", json!(false)),
            ("skills.include_instructions", json!(false)),
            ("web_search", json!("disabled")),
            ("project_doc_max_bytes", json!(0)),
            (
                "tools.experimental_request_user_input.enabled",
                json!(false),
            ),
        ] {
            cmd.arg("-c").arg(format!("{key}={value}"));
        }
        // A model's own settings add tools that no feature switch removes.
        let model = codex_models(home)
            .into_iter()
            .find(|m| m["slug"] == c.model.as_str());
        if let Some(mut model) = model {
            model["tool_mode"] = json!("direct");
            model["experimental_supported_tools"] = json!([]);
            model["apply_patch_tool_type"] = Value::Null;
            model["supports_search_tool"] = json!(false);
            let catalog = root.join("models.json");
            fs::write(&catalog, encode(&json!({ "models": [model] }))?)?;
            cmd.arg("-c")
                .arg(format!("model_catalog_json={}", json!(catalog)));
        }
        cmd.arg("-");
        Ok(cmd)
    }

    fn exchange(&self, c: &Config, p: &Probe, s: &mut Sample) -> Result<String> {
        // An empty folder leaves no project, memory or settings to discover.
        let root = tempfile::tempdir()?;
        let work = root.path().join("empty");
        fs::create_dir(&work)?;
        let mut cmd = match self.client {
            Client::Claude => self.claude(c),
            Client::Codex => self.codex(c, root.path(), &work)?,
        };
        cmd.current_dir(&work);
        let Some(out) = run(cmd, &p.prompt, Duration::from_secs(c.timeout.into()))? else {
            s.state = "Timeout".into();
            return Ok(String::new());
        };
        // Clients can mix plain warnings into the event stream.
        let events: Vec<Value> = out
            .text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let reply = match self.client {
            Client::Claude => claude_reply(&events),
            Client::Codex => codex_reply(&events),
        };
        let reply = match reply.unwrap_or_else(|| Err(failure(&out.problem))) {
            Ok(reply) => reply,
            Err((code, state)) => {
                s.code = code;
                s.state = state.into();
                return Ok(String::new());
            }
        };
        s.code = 200;
        s.first_ms = reply.first_ms;
        let text = transport::decode(&reply.body, s, "");
        if !reply.isolated {
            s.state = "Isolation failed".into();
        }
        Ok(text)
    }

    pub fn ask(&self, c: &Config, p: &Probe) -> Sample {
        let mut s = Sample {
            at: now(),
            probe: p.id.clone(),
            ..Default::default()
        };
        let start = Instant::now();
        let result = self.exchange(c, p, &mut s);
        s.elapsed = start.elapsed().as_millis() as u64;
        match result {
            Ok(text) if s.state.is_empty() => s.extract(p, &text, c.details),
            Ok(_) => (),
            Err(_) => s.state = "Client failed".into(),
        }
        s
    }
}

fn failure(text: &str) -> Failure {
    let text = text.to_lowercase();
    let has = |phrases: &[&str]| phrases.iter().any(|p| text.contains(p));
    if has(&["not logged in", "401 unauthorized"]) {
        (401, "Not signed in")
    } else if has(&["404 not found", "model is not supported", "does not exist"]) {
        (404, "Model unavailable")
    } else if has(&["status 429", "status: 429", "usage limit"]) {
        (429, "Usage limit reached")
    } else if has(&[
        "unexpected argument",
        "unknown option",
        "unknown feature flag",
        "unknown configuration field",
    ]) {
        (0, "Client version unsupported")
    } else if has(&[
        "status 5",
        "status: 5",
        "high demand",
        "stream disconnected",
    ]) {
        (503, "Service unavailable")
    } else {
        (0, "Client failed")
    }
}

// Both readers return None when the client quit before it reported any result.
fn claude_reply(events: &[Value]) -> Option<std::result::Result<Reply, Failure>> {
    let last = |kind: &str| events.iter().rfind(|e| e["type"] == kind);
    let result = last("result")?;
    let message = last("assistant").unwrap_or(&Value::Null);
    if result["is_error"] == true || result["subtype"] != "success" {
        let code = result["api_error_status"]
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or(0);
        return Some(Err(match (code, message["error"].as_str()) {
            (401, _) | (0, Some("authentication_failed")) => (401, "Not signed in"),
            (404, _) | (0, Some("model_not_found")) => (404, "Model unavailable"),
            (429, _) | (0, Some("rate_limit")) => (429, "Usage limit reached"),
            (500.., _) | (0, Some("server_error")) => (code.max(500), "Service unavailable"),
            _ => (code, "Client failed"),
        }));
    }
    let empty = |v: &Value| v.as_array().is_some_and(Vec::is_empty);
    let isolated = events
        .iter()
        .find(|e| e["type"] == "system" && e["subtype"] == "init")
        .is_some_and(|init| empty(&init["tools"]) && empty(&init["mcp_servers"]))
        && result["num_turns"] == 1;
    Some(Ok(Reply {
        body: json!({
            "model": message["message"]["model"],
            "stop_reason": result["stop_reason"],
            "usage": result["usage"],
            "content": [{"type":"text","text":result["result"]}],
        }),
        first_ms: result["ttft_ms"].as_u64(),
        isolated,
    }))
}

fn codex_reply(events: &[Value]) -> Option<std::result::Result<Reply, Failure>> {
    if let Some(failed) = events.iter().rfind(|e| e["type"] == "turn.failed") {
        let message = failed["error"]["message"].as_str().unwrap_or("");
        return Some(Err(failure(message)));
    }
    let usage = &events.iter().rfind(|e| e["type"] == "turn.completed")?["usage"];
    let items = || {
        events
            .iter()
            .filter(|e| e["type"] == "item.completed")
            .map(|e| &e["item"])
    };
    // Codex reports the features turned off above as warnings.
    let isolated = items().all(|item| {
        matches!(item["type"].as_str(), Some("agent_message" | "reasoning"))
            || (item["type"] == "error" && item["severity"] == "warning")
    });
    let text = items()
        .rfind(|item| item["type"] == "agent_message")
        .map(|item| &item["text"]);
    Some(Ok(Reply {
        body: json!({
            "status": "completed",
            "usage": {
                "input_tokens": usage["input_tokens"],
                "output_tokens": usage["output_tokens"],
                "input_tokens_details": {"cached_tokens": usage["cached_input_tokens"]},
            },
            "output": [{"content":[{"type":"output_text","text":text}]}],
        }),
        first_ms: None,
        isolated,
    }))
}
