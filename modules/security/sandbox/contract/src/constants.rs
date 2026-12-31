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

/// How long the program a proxy is in front of has to end once the proxy
/// is asked to stop, before the proxy kills it and all it started: past
/// the 30 seconds Link Harness takes to finish the turns it's answering.
/// Whatever stops a proxy gives it longer (`link_service::ENDS`), so the
/// proxy is never killed with its program still running.
pub const RUN_ENDS: std::time::Duration = std::time::Duration::from_secs(35);

/// How deep below a folder a sandbox writes a toolchain's project is
/// found, for its build folder (`toolchains.toml`): a project in a folder
/// of an agent's Home (`ledger/Cargo.toml`), or one a level further
/// (`work/ledger/Cargo.toml`), and one more.
pub const PROJECT_DEPTH: usize = 3;

/// The most folders looked in for a toolchain's projects under one
/// folder written: past it, a large folder's deeper projects aren't
/// found, and its start stays quick.
pub const PROJECT_FOLDERS: usize = 2000;

/// Where every program of a machine keeps temporary files, beside the folder
/// `TMPDIR` names.
pub const TEMPORARY: &[&str] = &["/tmp", "/var/tmp", "/dev/shm"];

/// A macOS framework bundle's extension (`Python.framework`), whose
/// programs run the rest of their version ([`FRAMEWORK_VERSIONS`]).
pub const FRAMEWORK: &str = "framework";

/// The folder of a macOS framework bundle that holds each of its
/// versions (`Python.framework/Versions/3.13/`).
pub const FRAMEWORK_VERSIONS: &str = "Versions";

/// The experimental capability by which a tool's server says, in
/// `initialize`, which of its calls it can put in words before they're
/// made: `{"calls": ["click"]}`. It's also the method that asks it to: the
/// call's `params` in, and out `words`, for whoever is asked, and `asked`,
/// what names exactly what they were asked about.
pub const DESCRIBE: &str = "link.local/describe";

/// The field of a call's metadata that carries `asked` back once it's
/// allowed: the server makes the call only while it still means that. Only
/// Link sets it.
pub const ASKED: &str = "link.local/asked";

/// How often the sandbox's bridge reaps what its tools' servers left to
/// it: longer than a server's stop keeps its own process unreaped.
pub const BRIDGE_REAP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

/// Where a Mac keeps the Command Line Tools and every Xcode, which
/// `developer_tools` opens.
pub const COMMAND_LINE_TOOLS: &str = "/Library/Developer";
pub const XCODES: &str = "/Applications";

/// The folder of macOS's launchers of the developer tools (`cc`, `git`).
pub const LAUNCHERS: &str = "/usr/bin";

/// In a developer folder, the programs both keep; and Xcode's compilers.
pub const DEVELOPER_BIN: &str = "usr/bin";
pub const XCODE_TOOLCHAIN_BIN: &str = "Toolchains/XcodeDefault.xctoolchain/usr/bin";

/// In a developer folder, the Mac's SDK: Xcode's, and the Command Line
/// Tools'. Each is the name that stays as they're updated.
pub const XCODE_SDK: &str = "Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk";
pub const COMMAND_LINE_SDK: &str = "SDKs/MacOSX.sdk";
