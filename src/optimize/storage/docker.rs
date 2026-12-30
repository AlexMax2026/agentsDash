//! Inspect a local Docker Desktop daemon only. Docker controls its shared storage.
use super::{Inventory, Row, disk};
use std::{path::Path, process::Command, time::Duration};

pub(super) fn append(home: &Path, report: &mut Inventory, budget: &disk::Budget) {
    #[cfg(target_os = "macos")]
    let (client, host) = {
        use std::os::unix::fs::FileTypeExt;
        let dir = home.join(".docker/run");
        let socket = dir.join("docker.sock");
        if !disk::plain_dir(&dir)
            || !socket
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_socket())
        {
            return;
        }
        (
            Path::new("/Applications/Docker.app/Contents/Resources/bin/docker"),
            format!("unix://{}", socket.display()),
        )
    };
    #[cfg(windows)]
    let (client, host) = (
        Path::new(r"C:\Program Files\Docker\Docker\resources\bin\docker.exe"),
        "npipe:////./pipe/docker_engine",
    );
    if !client.parent().is_some_and(disk::plain_dir) || !disk::plain_file(client) {
        return;
    }
    let mut cmd = Command::new(client);
    cmd.current_dir(home)
        .env_remove("DOCKER_CONTEXT")
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_CONFIG")
        .arg("--host")
        .arg(host)
        .args(["system", "df", "--format", "{{json .}}"]);
    let timeout = budget.time_left().min(Duration::from_secs(3));
    if timeout.is_zero() {
        return;
    }
    let output = crate::infra::program::run(cmd, "", timeout).ok().flatten();
    let rows = output.map(|o| parse(&o.text)).unwrap_or_default();
    if rows.is_empty() {
        report
            .warnings
            .push("The local Docker storage report is unavailable.".into());
    } else {
        report.rows.extend(rows);
    }
}

fn parse(raw: &str) -> Vec<Row> {
    raw.lines()
        .filter_map(|line| {
            let data: serde_json::Value = serde_json::from_str(line).ok()?;
            let name = match data["Type"].as_str()? {
                "Images" => "Docker images",
                "Build Cache" => "Docker build cache",
                "Containers" => "Docker containers",
                "Local Volumes" => "Docker volumes",
                _ => return None,
            };
            let size = data["Size"].as_str()?;
            let (number, unit) = size.split_at(size.find(|c: char| c.is_ascii_alphabetic())?);
            let scale = match unit {
                "B" => 1e-6,
                "kB" | "KB" => 1e-3,
                "MB" => 1.,
                "GB" => 1000.,
                "TB" => 1e6,
                _ => return None,
            };
            let mb = number.trim().parse::<f64>().ok()? * scale;
            if mb <= 0. || !mb.is_finite() {
                return None;
            }
            Some(Row {
                id: blake3::hash(name.as_bytes()).to_hex().to_string(),
                category: "docker",
                name: name.into(),
                project: "Docker Desktop".into(),
                path: "Local Docker engine".into(),
                mb: mb.ceil() as u64,
                days: -1,
                kind: "protected",
                reason:
                    "Docker manages this space. Shared layers and persistent data stay protected."
                        .into(),
            })
        })
        .collect()
}
