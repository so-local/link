//! What bounds an upgrade's reading of a file others may write.

use std::time::Duration;

/// The most a file of state holds for an upgrade to read it, as long as
/// the longest Link keeps, its approvals. In a safe, which no agent
/// writes, it's converted up to this too.
pub const STATE_BYTES: u64 = 64 << 20;

/// The most a JSON file of state holds outside a safe for an upgrade to
/// convert it: the worst an agent can write takes some 25 times its length
/// in memory. A longer one is still read for its schema, a conversation's
/// for one, and only one that has to change is too long.
pub const DATA_JSON_BYTES: u64 = 8 << 20;

/// The most a TOML file of state holds outside a safe, whose conversion
/// takes some 250 times its length: far more than any reader of one takes.
pub const DATA_TOML_BYTES: u64 = 1 << 20;

/// How long one program's stage waits in all for the locks of files other
/// programs hold: their writers hold one for a write.
pub const LOCKS_WAIT: Duration = Duration::from_secs(10);

/// How often a held lock is tried again.
pub const LOCK_RETRY: Duration = Duration::from_millis(20);
