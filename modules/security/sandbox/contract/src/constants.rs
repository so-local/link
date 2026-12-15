//! The sandbox contract's values: read here, used by their one name.

/// The most of bubblewrap's report of its sandbox read
/// ([`crate::bubblewrap::read_info`]): it names a process and a few
/// namespaces.
pub const MOST_INFO: u64 = 4096;

/// Bubblewrap's program as the system names its processes
/// (`/proc/<pid>/comm`): what a process in front of a sandbox ends when
/// bubblewrap leaves its first process running
/// (`link_secretive::process::end_left`).
pub const BUBBLEWRAP: &str = "bwrap";

/// How often a proxy in front of a program reaps what the program's
/// descendants left to it, their subreaper
/// (`link_secretive::process::reap_adopted`): a child ended and left a
/// zombie for this long has nothing waiting for it.
pub const REAP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// How deep below a folder a sandbox writes a toolchain's project is
/// found, for its build folder (`toolchains.toml`): a project in a folder
/// of an agent's Home (`ledger/Cargo.toml`), or one a level further
/// (`work/ledger/Cargo.toml`), and one more.
pub const PROJECT_DEPTH: usize = 3;

/// The most folders looked in for a toolchain's projects under one
/// folder written: past it, a large folder's deeper projects aren't
/// found, and its start stays quick.
pub const PROJECT_FOLDERS: usize = 2000;

/// A macOS framework bundle's extension (`Python.framework`), whose
/// programs run the rest of their version ([`FRAMEWORK_VERSIONS`]).
pub const FRAMEWORK: &str = "framework";

/// The folder of a macOS framework bundle that holds each of its
/// versions (`Python.framework/Versions/3.13/`).
pub const FRAMEWORK_VERSIONS: &str = "Versions";
