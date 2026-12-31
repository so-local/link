//! The scheduler's times that both its runner and whoever keeps it going
//! read.

/// How long a runner goes on, in seconds, before it counts as running
/// again: one that starts and stops at once is still down.
pub const STEADY_SECS: u64 = 60;
