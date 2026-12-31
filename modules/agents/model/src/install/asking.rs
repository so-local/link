//! Whether the Ollama at its usual address may be asked, and answers.

use link_format::{Address, Out, Report, cmd, phrase, sentence};

use super::{OLLAMA, ollama_installed, start_ollama};
use crate::discover;

/// An error where another user's program listens at [`OLLAMA`] and nobody
/// added it: a model pulled there would be theirs, and never found here.
pub fn yours() -> Result<(), Report> {
    if !discover::theirs(OLLAMA) {
        return Ok(());
    }
    Err(Report::error(sentence!(
        "Another user's program listens at {}, so nothing is asked of it.",
        Address::new(OLLAMA)
    ))
    .next(
        cmd!("lnk model runtime add {}", Address::new(OLLAMA)),
        "use it if you trust it, then try again",
    ))
}

/// Whether an Ollama that may be asked answers at [`OLLAMA`].
pub async fn ollama_running() -> bool {
    !discover::theirs(OLLAMA) && discover::probe_one("Ollama", OLLAMA).await.is_some()
}

/// `lnk model list --start`: an installed Ollama that isn't running,
/// started.
pub async fn start_installed(out: &mut Out) {
    // Where another user's holds the address, none can start.
    if yours().is_err() || ollama_running().await {
        return;
    }
    if let Some(ollama) = ollama_installed() {
        let _wait = out.activity(phrase!("Starting Ollama"));
        start_ollama(&ollama).await;
    }
}
