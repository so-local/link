//! The formatter's own limits.

use std::time::Duration;

/// How long a panic on a command's own thread waits to be the command's
/// report: long enough to unwind the command, its drops stopping what it
/// started. After it, the panic was caught further in, and is said.
pub(crate) const PANIC_UNWINDS_WITHIN: Duration = Duration::from_secs(2);

/// How often a question on the terminal looks whether it's over.
pub(crate) const QUESTION_LOOK: Duration = Duration::from_millis(200);

/// The variable a test gives another [`PANIC_UNWINDS_WITHIN`] in, in
/// milliseconds: a debug build's alone.
pub(crate) const PANICS_HELD: &str = "LNK_PANICS_HELD_MS";
