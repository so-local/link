//! The model module's fixed values.

use std::time::Duration;

/// How long `lnk model serve --json` answers the requests it already took
/// once its owner closes its stdin, its port already closed: then it ends.
pub const ANSWERING_AFTER_OWNER: Duration = Duration::from_secs(10);

/// The largest Ollama app downloaded, in bytes: many times its size, so a
/// download that never ends doesn't fill the disk.
pub const OLLAMA_APP_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// The largest install script of Ollama's downloaded, in bytes.
pub const OLLAMA_SCRIPT_BYTES: u64 = 1024 * 1024;

/// Redirects followed to Ollama's download, each to HTTPS.
pub const DOWNLOAD_REDIRECTS: usize = 10;

/// How long Ollama's download may go without sending anything.
pub const DOWNLOAD_STALL: Duration = Duration::from_secs(60);
