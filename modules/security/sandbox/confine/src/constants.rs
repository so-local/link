//! The confinement's values: read here, used by their one name.

/// The variable naming the file of certificate authorities a program
/// trusts: OpenSSL's, and so curl's, Python's, uv's and rustls's.
pub const CA_FILE: &str = "SSL_CERT_FILE";

/// The most of one file of git's settings that's read, in bytes, and the
/// most files read of what one folder's settings include: far past what
/// anyone keeps, so past either the sandbox is refused by the file's name.
pub const SETTINGS_BYTES: u64 = 4 << 20;
pub const SETTINGS_FILES: usize = 4096;

/// The most of a repository's HEAD git reads, in bytes.
pub const HEAD_BYTES: u64 = 255;

/// Where what a sandboxed program made in your own folders is put aside, in
/// the folder that keeps what sandboxes hold, each in one of its own by
/// number.
pub const SET_ASIDE: &str = "set-aside";

/// Where, in one of Link's own folders, what a sandboxed program made there at
/// a name its owner's tools run is kept from one run to the next.
pub const KEPT_WITHIN: &[&str] = &[".lnk", "kept"];

/// What begins the name of the folder a copy of a kept repository goes to,
/// before a number of the repository's own.
pub const RECOVERED: &str = "recovered";

/// Beside it, the folder of a file for each sandbox that runs.
pub const RUNS: &str = "running";

/// How long a sandbox waits for another that's starting or ending before it
/// says so.
pub const WAITS_UNSAID: std::time::Duration = std::time::Duration::from_secs(3);

/// Where a saved command's mounts go among bubblewrap's options, decided as
/// each run starts: a word bubblewrap refuses, so nothing runs without them.
pub const MOUNTS_HERE: &str = "--link-mounts";

/// The machine's own git settings: where Linux keeps them, and beside the
/// git that Homebrew installs and Apple's. Each is read where it's there,
/// since which git a person runs isn't known.
pub const SYSTEM_SETTINGS: &[&str] = &[
    "/etc/gitconfig",
    "/Library/Developer/CommandLineTools/usr/share/git-core/gitconfig",
    "/Applications/Xcode.app/Contents/Developer/usr/share/git-core/gitconfig",
];

/// Those of a git Homebrew installed, in its prefix.
pub const HOMEBREW_SETTINGS: &str = "etc/gitconfig";

/// The most links one path is followed through, as Linux counts them.
pub const LINKS_FOLLOWED: usize = 40;

/// `fchmodat2`'s system call number, 452 on every Linux architecture.
/// The libc crate names it on some targets and not others (aarch64), so
/// the seccomp filter names it here, once.
#[cfg(target_os = "linux")]
pub const SYS_FCHMODAT2: libc::c_long = 452;

/// The folders a machine keeps for every user to write: its temporary
/// folders, and the X server's sockets' in one. Named, since root owns
/// most and may run a sandbox too, so neither their owner nor their mode
/// tells one from a project root's sandbox opened.
pub const EVERYONES_FOLDERS: &[&str] = &[
    "/tmp",
    "/tmp/.ICE-unix",
    "/tmp/.X11-unix",
    "/var/tmp",
    "/dev/shm",
    "/private/tmp",
    "/private/tmp/.ICE-unix",
    "/private/tmp/.X11-unix",
    "/private/var/tmp",
];

/// The system's folders that others keep their own in: a machine's owner
/// builds in `/usr/local/src`, serves from `/var/www`, and unpacks a
/// server into `/opt/<name>`. None is written itself when root runs a
/// sandbox, and a folder in one is a project's, but for
/// [`HELD_IN_SHARED`].
pub const SHARED_FOLDERS: &[&str] = &[
    "/opt",
    "/usr/local",
    "/usr/local/src",
    "/usr/src",
    "/var",
    "/private/var",
    "/dev/shm",
    // Where a desktop mounts the disks you plug in.
    "/run/media",
];

/// What the system or a package manager keeps in [`SHARED_FOLDERS`]:
/// programs, libraries and settings that run or are read outside every
/// sandbox, and the folders whose links lead to them.
pub const HELD_IN_SHARED: &[&str] = &[
    // The names the Filesystem Hierarchy Standard keeps in /opt, and
    // Homebrew's and MacPorts' prefixes there.
    "/opt/bin",
    "/opt/doc",
    "/opt/etc",
    "/opt/homebrew",
    "/opt/include",
    "/opt/info",
    "/opt/lib",
    "/opt/local",
    "/opt/man",
    "/opt/sbin",
    // The standard's in /usr/local, and Homebrew's.
    "/usr/local/Caskroom",
    "/usr/local/Cellar",
    "/usr/local/Frameworks",
    "/usr/local/Homebrew",
    "/usr/local/bin",
    "/usr/local/etc",
    "/usr/local/games",
    "/usr/local/include",
    "/usr/local/lib",
    "/usr/local/lib32",
    "/usr/local/lib64",
    "/usr/local/libexec",
    "/usr/local/man",
    "/usr/local/opt",
    "/usr/local/sbin",
    "/usr/local/share",
    // What runs at a time of its own, and the package managers' records.
    "/var/spool/anacron",
    "/var/spool/at",
    "/var/spool/cron",
    "/var/spool/fcron",
    "/var/spool/incron",
    "/var/lib/apt",
    "/var/lib/dpkg",
    "/var/lib/flatpak",
    "/var/lib/pacman",
    "/var/lib/rpm",
    "/var/lib/snapd",
    "/var/lib/systemd",
    // What builds the kernel's modules, sets the machine up as it starts,
    // decides who may do what, and holds containers root runs.
    "/var/lib/cloud",
    "/var/lib/containerd",
    "/var/lib/containers",
    "/var/lib/dkms",
    "/var/lib/docker",
    "/var/lib/polkit-1",
    // macOS's own: its accounts and settings, its jobs, and which shell
    // and developer tools it runs.
    "/private/var/at",
    "/private/var/db",
    "/private/var/select",
];

/// The most words bubblewrap reads after its name, its command's among them
/// (`MAX_ARGS`): past them it starts nothing.
#[cfg(target_os = "linux")]
pub const BUBBLEWRAP_WORDS: usize = 9000;

/// How soon a covered path is looked at again where no watch tells of a
/// change: while the folders above it change, and at most, once they rest.
#[cfg(target_os = "linux")]
pub const LOOKS_AGAIN: std::time::Duration = std::time::Duration::from_millis(4);
#[cfg(target_os = "linux")]
pub const LOOKS_AT_REST: std::time::Duration = std::time::Duration::from_millis(50);

/// A second name a file has as it's covered again: how long an editor's own may
/// last, how long one is looked for, and how many times.
#[cfg(target_os = "linux")]
pub const NAMES_LAST: std::time::Duration = std::time::Duration::from_millis(200);
#[cfg(target_os = "linux")]
pub const NAMES_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);
#[cfg(target_os = "linux")]
pub const NAMES_LOOKS: usize = 3;

/// How long after its sandbox the helper that covers paths may take to end: it
/// looks once more for second names ([`NAMES_WITHIN`]), after one it's at.
#[cfg(target_os = "linux")]
pub const HELPER_ENDS: std::time::Duration = std::time::Duration::from_secs(12);

/// How long starting the helper that covers paths is tried, and how often.
#[cfg(target_os = "linux")]
pub const HELPER_STARTS: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(target_os = "linux")]
pub const HELPER_TRIES: std::time::Duration = std::time::Duration::from_millis(20);

/// How long the first program in a sandbox waits for a path that was replaced
/// as it started to be covered again, and how often it looks.
#[cfg(target_os = "linux")]
pub const COVERED_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);
#[cfg(target_os = "linux")]
pub const COVERED_LOOKS: std::time::Duration = std::time::Duration::from_millis(1);
