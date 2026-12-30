#[cfg(target_os = "macos")]
use agentsdash::infra::parent;
use anyhow::Result;
use std::{
    env,
    io::{self, BufWriter, Write},
};

fn main() -> Result<()> {
    let args = env::args().collect::<Vec<_>>();
    #[cfg(target_os = "macos")]
    match args.get(1).map(String::as_str) {
        // `watch` serves until it is told to quit and `via` becomes the client it launches.
        Some("watch" | "via") => (),
        Some("follow") => std::process::exit(parent::run(&args[2..])?),
        _ => parent::follow()?,
    }
    let mut out = BufWriter::with_capacity(64 * 1024, io::stdout());
    if let Some(value) = agentsdash::app::dispatch(&args, &mut out)? {
        serde_json::to_writer(&mut out, &value)?;
        writeln!(out)?;
        out.flush()?;
    }
    Ok(())
}
