//! What a program answered, or why it didn't: a failed run is said
//! with the program's own stderr, never dropped.

use std::process::{Command, Output};

use link_format::aside_failed;
use serde::de::DeserializeOwned;

/// The last few KB of what a program said on stderr.
pub(crate) fn stderr_of(output: &Output) -> String {
    link_format::said_as_written(&output.stderr)
}

/// Why `output` is a failure: how the program ended and what it said.
pub(crate) fn why_failed(output: &Output) -> String {
    format!("it ended with {}: {}", output.status, stderr_of(output))
}

/// The JSON `command` printed. When it can't run, ends in failure or
/// prints what `T` can't read, the failure is said, naming `what`, and
/// there is no answer.
pub(crate) fn json_of<T: DeserializeOwned>(command: &mut Command, what: &str) -> Option<T> {
    let output = match command.output() {
        Ok(output) => output,
        Err(err) => {
            aside_failed(&format!("run {what}"), &err);
            return None;
        }
    };
    if !output.status.success() {
        aside_failed(&format!("run {what}"), &why_failed(&output));
        return None;
    }
    match serde_json::from_slice(&output.stdout) {
        Ok(answer) => Some(answer),
        Err(err) => {
            aside_failed(&format!("read what {what} printed"), &err);
            None
        }
    }
}

/// Runs `command` for its effect, saying `what` when it can't run or
/// ends in failure, with what it said on stderr.
pub(crate) fn run_noted(command: &mut Command, what: &str) {
    match command.output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => aside_failed(what, &why_failed(&output)),
        Err(err) => aside_failed(what, &err),
    }
}
