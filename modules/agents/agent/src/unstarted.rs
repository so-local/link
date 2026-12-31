//! Why an agent's last start in the background failed, kept until one
//! starts it: a start its bridge asked for (what it may reach changed
//! while it slept) has nobody in front of it to read why.

use std::path::PathBuf;

use link_format::WithinExt;

use crate::settings;

/// Where it's kept: beside the agent's settings, where no harness reaches.
fn path(agent: &str) -> PathBuf {
    settings::config_of(agent).join(crate::constants::UNSTARTED)
}

/// Keeps that agent `agent`'s start failed, and `why`. One with no
/// settings here is no agent, and nothing is kept.
pub fn failed(agent: &str, why: &str) {
    let path = path(agent);
    if path.parent().is_some_and(std::path::Path::is_dir) {
        link_format::Reported::reported(
            link_files::write_private(&path, why.as_bytes()),
            "keep why the agent's start failed",
        );
    }
}

/// Forgets it: the agent starts, or was stopped by its owner.
pub fn forget(agent: &str) {
    let path = path(agent);
    link_format::aside_unless_missing(&path, std::fs::remove_file(&path));
}

/// How long ago agent `agent`'s last start failed, if it did. By a clock
/// set back since, long enough ago for anything.
pub fn since(agent: &str) -> anyhow::Result<Option<std::time::Duration>> {
    let path = path(agent);
    match std::fs::metadata(&path).and_then(|kept| kept.modified()) {
        Ok(at) => Ok(Some(at.elapsed().unwrap_or(std::time::Duration::MAX))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).within(format!("reading {}", path.display())),
    }
}

/// Why agent `agent`'s last start failed, if it did.
pub fn why(agent: &str) -> anyhow::Result<Option<String>> {
    let path = path(agent);
    match std::fs::read(&path) {
        Ok(why) => Ok(Some(String::from_utf8_lossy(&why).trim().to_string())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).within(format!("reading {}", path.display())),
    }
}
