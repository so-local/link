//! Values the sandbox's commands use where TOML can't hold them.

/// How many of the latest calls `lnk sandbox log show` shows when `--lines`
/// is left out.
pub const LOG_LINES: usize = 40;

/// The variable a program on this machine's loopback reaches its proxy
/// by, whose address carries the run's proxy secret (`sandbox proxy
/// --pointed-by`).
pub const POINTED_BY: &str = "HTTPS_PROXY";

/// How much of the end of what a shared tool's server wrote on its errors
/// its hub keeps, to say why the server ended before it started.
pub const SERVER_ERRORS_KEPT: usize = 4096;

/// How long a shared tool's hub waits for its server's errors to close
/// once its output has, before it says what it kept: a process the server
/// left behind can hold them open.
pub const SERVER_ERRORS_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
