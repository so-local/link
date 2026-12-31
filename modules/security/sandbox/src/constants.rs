//! Values the sandbox's commands use where TOML can't hold them.

/// How many of the latest calls `lnk sandbox log show` shows when `--lines`
/// is left out.
pub const LOG_LINES: usize = 40;

/// How many links are followed on the way to a program, as Linux follows.
pub const LINKS_FOLLOWED: usize = 40;

/// The folders of Link's data a specification may write, each a harness's
/// own home.
pub const WRITTEN_DATA: &[link_files::layout::Hidden] = &[
    link_files::layout::Hidden::Claude,
    link_files::layout::Hidden::Codex,
    link_files::layout::Hidden::OpenclawDoctorRelease,
];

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

/// How long a call whose question was answered waits to learn whether its
/// caller may still reach it, before it's refused.
pub const REACH_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);

/// How often tool bridges and namespaces release idle provider sessions.
pub const TOOL_SWEEP: std::time::Duration = std::time::Duration::from_secs(1);

/// How long a tool's server may take none of what it's sent before it's
/// taken to have stopped reading, and its session is ended. The time a call
/// it already has is waited for doesn't count: it may read nothing while it
/// works on one.
pub const TOOL_READS: std::time::Duration = std::time::Duration::from_secs(120);

/// How long a call whose caller left is followed to its answer: as long as
/// the bridge itself stays with no call ([`crate::bridges::IDLE`]). Past it,
/// its outcome is settled as not known, and its tool is stopped once no other
/// call needs it.
pub const CALL_FOLLOWED: std::time::Duration = crate::bridges::IDLE;

/// How many such calls one agent has at most: one more ends the oldest's.
pub const MOST_CALLS_LEFT: usize = 8;

/// How often a call that's about to be made looks whether its tool has room
/// for the end of it, and tries a lock another program holds.
pub const CALL_LOOK: std::time::Duration = std::time::Duration::from_millis(5);

/// How long a call waits for a lock another program holds.
pub const CALL_LOCKS: std::time::Duration = std::time::Duration::from_secs(10);

/// How long what a call's caller may reach is good for, once asked: one made
/// later asks again.
pub const GRANT_FRESH: std::time::Duration = std::time::Duration::from_millis(100);

/// How long a call's server is given to take the word that the call is
/// cancelled, once its caller left.
pub const TOOL_LEFT: std::time::Duration = std::time::Duration::from_secs(5);

/// How long a namespace's provider that didn't start is taken not to: those
/// that want it meanwhile are told so, not each made to wait for it again.
pub const TOOL_UNSTARTED: std::time::Duration = std::time::Duration::from_secs(5);

/// The most questions one agent's tool calls have waiting at once, answered
/// or not wanted anymore: each waits on a thread every agent's calls share.
pub const TOOL_QUESTIONS: usize = 8;

/// How `lnk sandbox try-exec` ends where it couldn't try: what it tries
/// then says nothing of the sandbox.
pub const UNTRIED: i32 = 62;

/// The programs of Link's modules whose tools only Link declares, each with
/// the command that serves them. What one says only reads on this machine
/// is Link's own word.
pub const OWN_SERVERS: &[(&str, &str)] = &[
    ("lnk-browser-tool", "serve"),
    ("lnk-code-tool", "serve"),
    ("lnk-desktop-tool", "serve"),
    ("lnk-file-tool", "serve"),
    ("lnk-notepad-tool", "serve"),
    ("lnk-run-tool", "serve"),
    ("lnk-scheduler-tool", "serve"),
];

/// The names Link's own MCP clients give as they start a tool's session:
/// each reads an answer's typed copy beside its text.
pub const OWN_CLIENTS: &[&str] = &[
    "link-action",
    "link-mini",
    "link-namespace",
    "link-sandbox",
    "lnk",
    "lnk-harness",
    "lnk-mini-harness",
];

/// Link's namespace server: the program and command. What it says of a
/// call's stops, and of what only reads, is the bridge's own.
pub const NAMESPACE_SERVER: (&str, &str) = ("lnk-sandbox", "mcp-namespace");

/// Where the check's probes find their programs, and those of them a machine
/// may not have.
pub const PROBES_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
pub const PROBES_PROGRAMS: &[&str] = &["curl", "ps", "python3"];

/// How often, in milliseconds, a check looks whether its probe is ready for a
/// file to be saved again.
pub const SAVED_LOOKS: u64 = 10;

/// What a run's own folder for temporary files is named, before a random word.
pub const SCRATCH_PREFIX: &str = "lnk-";

/// The variable whose value macOS's own library adds to the folder it says
/// temporary files go in (`confstr`), where it heeds it.
pub const SCRATCH_SUFFIX_VAR: &str = "DIRHELPER_USER_DIR_SUFFIX";

/// How much of a random word a sandbox's name ends in.
pub const STARTED_CHARS: usize = 8;
