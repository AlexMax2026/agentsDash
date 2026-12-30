use crate::{
    gateway::{config::ROUTES, storage::new_launch},
    infra::{paths::Paths, program::Program},
};
use anyhow::{Context, Result};
use serde_json::json;
use std::env;
#[cfg(unix)]
use std::os::unix::process::CommandExt;

pub(super) fn launch(paths: &Paths, client: &str, args: &[String]) -> Result<()> {
    let index = ROUTES
        .iter()
        .position(|s| *s == client)
        .context("Expected codex, claude or agy")?;
    let state = super::admin(paths, "status", json!({}))?;
    let base = state["urls"][index]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("Enable the gateway and start monitoring first")?;
    if index == 2 {
        let settings = paths.home.join(".gemini/antigravity-cli/settings.json");
        let mut dir = paths.home.clone();
        for component in settings.strip_prefix(&paths.home)?.components() {
            dir.push(component);
            anyhow::ensure!(
                std::fs::symlink_metadata(&dir).is_ok_and(|m| !crate::infra::platform::linked(&m)),
                "Use agy with a local Gemini API provider configuration"
            );
        }
        let config: serde_json::Value = serde_json::from_reader(std::fs::File::open(settings)?)?;
        anyhow::ensure!(
            config["modelProvider"] == "gemini"
                && env::var_os("GEMINI_API_KEY").is_some_and(|s| !s.is_empty()),
            "agy routing requires modelProvider set to gemini and GEMINI_API_KEY"
        );
    }
    let mut cmd = Program::interactive(paths, client)?;
    let base = format!("{base}/run/{}", new_launch(paths)?);
    match index {
        0 => {
            cmd.args([
                "-c",
                "model_provider=\"agentsdash\"",
                "-c",
                "model_providers.agentsdash.name=\"agentsDash\"",
                "-c",
                "model_providers.agentsdash.wire_api=\"responses\"",
                "-c",
                "model_providers.agentsdash.env_key=\"OPENAI_API_KEY\"",
                "-c",
                "model_providers.agentsdash.supports_websockets=false",
                "-c",
                &format!("model_providers.agentsdash.base_url=\"{base}/v1\""),
            ]);
        }
        1 => {
            cmd.env("ANTHROPIC_BASE_URL", base);
        }
        _ => {
            cmd.env("GOOGLE_GEMINI_BASE_URL", base);
        }
    }
    #[cfg(unix)]
    {
        Err(cmd.args(args).exec().into())
    }
    #[cfg(windows)]
    {
        let status = cmd.args(args).status()?;
        std::process::exit(status.code().unwrap_or(1));
    }
}
