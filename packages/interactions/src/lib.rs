//! Questions, approvals and stops, each a few small files of an agent's own.

pub use link_interactions_contract::*;
pub mod capabilities;
pub mod chains;
mod constants;
pub mod native;
pub mod presence;
pub mod questions;
pub mod reached;
pub mod render;
pub mod reply;
pub mod sources;
pub mod stops;
pub mod turns;
mod validation;
pub mod watch;
mod whole;
pub use constants::{
    ALLOW_ONCE, MAX_WORDS_CHARS, ONCE, STORE_VAR, UNCLEAR, WEBHOOK_SOURCE, WORK_URL_VAR,
};
pub use validation::shows_whole;

/// How many hex digits name a call's or a conversation's file.
const KEY_LENGTH: usize = 32;

/// The name of `named` as a file's: a digest of it, as it may hold
/// anything.
fn key(named: &[u8]) -> String {
    link_digest::sha256(named)[..KEY_LENGTH].to_string()
}

/// Whether `name` is one [`key`] gives.
fn is_key(name: &str) -> bool {
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    name.len() == KEY_LENGTH && name.bytes().all(hex)
}

/// Removes the folder of `agent`, by its ID, from the approvals folder
/// `approvals`: its questions and its stops, as it's deleted. None there
/// is as good.
pub fn forget_agent(approvals: &std::path::Path, agent: &str) -> anyhow::Result<()> {
    anyhow::ensure!(questions::plain(agent), "{agent:?} isn't an agent's ID");
    let folder = approvals.join(agent);
    match folder.symlink_metadata() {
        Ok(_) => link_files::moving::remove_whole(&folder),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(anyhow::Error::from(err).context(format!("reading {}", folder.display()))),
    }
}

/// Wall-clock deadlines include delivery and queueing time.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
link_test_kit::program!(system);
