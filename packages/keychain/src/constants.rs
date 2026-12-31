//! The Keychain's limits, each named once.

use std::time::Duration;

/// How long `security` has to answer. It answers in well under a second
/// unless it is showing a person a dialog, which Link never waits on.
pub const ANSWERS_WITHIN: Duration = Duration::from_secs(15);

/// The longest line `security -i` reads as one command, its newline
/// included: `fgets` fills its buffer of 4096 bytes and keeps the last for
/// the NUL that ends a string. It takes what is past that for commands of
/// their own, and prints them.
pub const LINE_MAX: usize = 4095;
