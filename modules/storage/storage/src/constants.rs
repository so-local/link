//! The limits of what Link asks of the engine and of the disk here.

/// The most bytes copied at once to be sent, or brought at once before
/// they're put in place: a file larger is a part of its own.
pub const COPIED_MAX: u64 = 1 << 30;

/// The most files, and bytes, a push sends before it checks and records
/// them: a file larger is a run of its own. A push that's stopped asks
/// again for no more than that.
pub const RUN_FILES: usize = 5_000;
pub const RUN_BYTES: u64 = 1 << 30;

/// The most of a push's time that saving what it sent takes, as one part
/// in so many: the whole list is written each time, and may be long.
pub const SAVING_SHARE: u32 = 20;

/// What copies to be sent leave free on the disk they're made on.
pub const LEFT_FREE: u64 = 256 << 20;

/// How many files go to or come from a bucket at once while each is at
/// most this large: the engine's own few otherwise. And how many it
/// compares at once.
pub const SMALL_AT_ONCE: usize = 32;
pub const SMALL_FILE: u64 = 4 << 20;

/// rclone's flags for how fast it goes, whatever it does.
pub const PACE: &[&str] = &["--checkers", "--tpslimit", "--tpslimit-burst", "--bwlimit"];

/// The settings of rclone's types that hold a secret rclone 1.75.1 doesn't
/// mark as one: an HTTP or WebDAV storage's headers, which may be a
/// `Cookie` or an `Authorization`, and a few types' keys and tokens.
pub const UNMARKED_SECRETS: &[&str] = &[
    "headers",
    "ibm_api_key",
    "sse_customer_key",
    "token",
    "web_token",
];

/// How many names a bucket lists in one request.
pub const LISTED_AT_ONCE: usize = 1_000;

/// How many files Link copies from a drive at once.
pub const COPIED_AT_ONCE: usize = 8;

/// How many files a password is tried on: a wrong one names a few by
/// chance, and opens none.
pub const PASSWORD_TRIES: usize = 5;

/// How many objects one run of the engine fetches at once.
pub const FETCHED_AT_ONCE: usize = 32;

/// What rclone's decryption says of an object that can never be read
/// (`backend/crypt/cipher.go`): its bytes aren't what was written.
pub const UNDECRYPTABLE: [&str; 4] = [
    "failed to authenticate decrypted block",
    "file is too short to be encrypted",
    "file has truncated block header",
    "not an encrypted file - bad magic string",
];

/// How many times an object its bucket lists as holding something, and
/// answers for with nothing, is read before that's an error.
pub const READS: u32 = 4;

/// How long between those reads.
pub const READ_AGAIN: std::time::Duration = std::time::Duration::from_millis(200);

/// The folder Link keeps its folders' files in (`local-link/personal`,
/// `local-link/<kind>-<id>`), on storage that has folders rather than
/// buckets (a drive, Dropbox, SFTP).
pub const DRIVE_FOLDER: &str = "local-link";

/// The most files one report gives a command of their own.
pub const COMMANDS_SHOWN: usize = 5;

/// The paths, anywhere in a folder, of files a program runs or obeys
/// without being asked to, once someone enters the folder or opens it: a
/// name ending in `/` is all it holds. A pull says when it brings one.
pub const RUN_UNASKED: [&str; 5] = [
    ".envrc",
    ".git/config",
    ".git/hooks/",
    ".husky/",
    ".vscode/tasks.json",
];
