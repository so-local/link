//! Bind sources opened at launch, one component at a time without
//! following links, and compared with what was mounted.
//!
//! Bubblewrap can't mount what it's handed open: it asks the kernel for
//! that folder's path and mounts what the path leads to by then. So the
//! sandbox's first program compares each mount with what was opened here
//! ([`verify`]), and where one is another folder, runs nothing.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, ensure};

use crate::constants::BUBBLEWRAP_WORDS;
use crate::reopened::{Seen, look};

pub struct Pins(Vec<File>);

impl Pins {
    /// Pin every mount source before starting bubblewrap. A missing
    /// optional source stays absent, even if it appears after this check.
    pub fn of(argv: &mut Vec<String>) -> anyhow::Result<Self> {
        let mut pins = Self(Vec::new());
        // Those still to come.
        let mut later = sure(argv);
        let mut at = 1;
        while at < argv.len() && argv[at] != "--" {
            let flag = argv[at].as_str();
            let bind = matches!(
                flag,
                "--bind" | "--bind-try" | "--ro-bind" | "--ro-bind-try"
            );
            let count = arity(flag).with_context(|| {
                format!("unknown sandbox mount option {flag:?}; target not started")
            })?;
            ensure!(
                at + count < argv.len(),
                "incomplete sandbox mount option {flag}"
            );
            // A mount a later one of the same place covers shows nothing,
            // but bubblewrap would still resolve its source: left out.
            if let Some(left) = surely(argv, at).and_then(|dest| later.get_mut(dest)) {
                *left -= 1;
            }
            if bind && later.get(&argv[at + 2]).is_some_and(|left| *left > 0) {
                argv.drain(at..at + 3);
                continue;
            }
            if bind {
                let source = Path::new(&argv[at + 1]);
                match open(source).and_then(|file| Held::of(file, flag, source)) {
                    Ok(Held::Named(file)) => {
                        argv[at + 1] = format!("/proc/self/fd/{}", file.as_raw_fd());
                        pins.0.push(file);
                    }
                    Ok(Held::Copied(file, mode)) => {
                        let dest = argv[at + 2].clone();
                        let fd = file.as_raw_fd().to_string();
                        let mode = format!("{:o}", mode & 0o777);
                        argv.splice(
                            at..at + 3,
                            ["--perms".into(), mode, "--ro-bind-data".into(), fd, dest],
                        );
                        pins.0.push(file);
                        at += 5;
                        continue;
                    }
                    Ok(Held::Gone) if flag.ends_with("-try") => {
                        argv.drain(at..at + 3);
                        continue;
                    }
                    Ok(Held::Gone) => anyhow::bail!(
                        "sandbox source {} was removed after it was pinned; target not started",
                        source.display()
                    ),
                    Err(error)
                        if flag.ends_with("-try")
                            && error.kind() == std::io::ErrorKind::NotFound =>
                    {
                        argv.drain(at..at + 3);
                        continue;
                    }
                    Err(error) if error.raw_os_error() == Some(libc::EMFILE) => {
                        return Err(too_many(&mounts(argv)));
                    }
                    Err(error) => {
                        return Err(error).with_context(|| {
                            format!(
                                "pinning sandbox source {}; target not started",
                                source.display()
                            )
                        });
                    }
                }
            }
            at += count + 1;
        }
        ensure!(at < argv.len(), "sandbox mount command has no --");
        // Its first program, this one, is told what each is to be.
        if argv.get(at + 2).is_some_and(|verb| verb == "confine") {
            let told = pins.told(argv)?;
            argv.splice(at + 3..at + 3, told);
        }
        let words = argv.len() - 1;
        if words > BUBBLEWRAP_WORDS {
            let own = commands_own(&argv[at + 1..]);
            // What takes the most of them is what can be made less.
            return Err(match own > words - own {
                true => too_long(own, words - own),
                false => too_many(&mounts(argv)),
            });
        }
        Ok(pins)
    }

    /// `--pinned` for each mount of a held folder or file that no later
    /// mount covers.
    fn told(&self, argv: &[String]) -> anyhow::Result<Vec<String>> {
        use std::os::unix::fs::MetadataExt;
        let by_name: HashMap<String, &File> = self
            .0
            .iter()
            .map(|file| (format!("/proc/self/fd/{}", file.as_raw_fd()), file))
            .collect();
        let mut later: HashSet<&Path> = HashSet::new();
        let mut told = Vec::new();
        // The last first: what's mounted after each is known then.
        for (source, dest) in mounts(argv).into_iter().rev() {
            let dest = Path::new(dest);
            let covered = dest.ancestors().any(|above| later.contains(above));
            later.insert(dest);
            let Some(held) = source.and_then(|source| by_name.get(source)) else {
                continue;
            };
            if covered {
                continue;
            }
            let held = held.metadata()?;
            let which = format!("{}:{}:{}", held.dev(), held.ino(), dest.display());
            told.push(["--pinned".into(), which]);
        }
        told.reverse();
        Ok(told.into_iter().flatten().collect())
    }

    /// Only bubblewrap inherits the descriptors. The confiner closes
    /// inherited descriptors before the target can run.
    pub fn pass_to(&self, command: &mut std::process::Command) {
        let fds: Vec<_> = self.0.iter().map(AsRawFd::as_raw_fd).collect();
        // SAFETY: only async-signal-safe fcntl calls in the child, on the
        // descriptors kept alive by this Pins until spawn returns.
        unsafe {
            command.pre_exec(move || {
                for fd in &fds {
                    if libc::fcntl(*fd, libc::F_SETFD, 0) == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
    }
}

/// Why nothing starts with so many `mounts`: more than bubblewrap takes, or
/// than this process may hold open.
fn too_many(mounts: &[(Option<&str>, &str)]) -> anyhow::Error {
    anyhow::anyhow!(
        "the sandbox is given, keeps and hides {} separate paths, more than can be mounted at once; \
         target not started. Name a folder that holds many of them in place of each",
        mounts.len()
    )
}

/// How many words the command itself has, of `inside`, what's after
/// bubblewrap's `--`: this program's are first where it's the first to run.
fn commands_own(inside: &[String]) -> usize {
    let ours = inside.get(1).is_some_and(|verb| verb == "confine");
    let ends = inside.iter().position(|word| ours && word == "--");
    inside.len() - ends.map_or(0, |ends| ends + 1)
}

/// Why nothing starts for a command of `own` words, where the sandbox needs
/// `rest` beside.
fn too_long(own: usize, rest: usize) -> anyhow::Error {
    anyhow::anyhow!(
        "the command is {own} words long, and a sandbox takes {} at most here; target not started. \
         Put them in a file it reads, or pipe them to it",
        BUBBLEWRAP_WORDS.saturating_sub(rest)
    )
}

/// Each of `argv`'s mounts, in order: its source where it's a bind, and
/// where it's mounted.
fn mounts(argv: &[String]) -> Vec<(Option<&str>, &str)> {
    let mut found = Vec::new();
    let mut at = 1;
    while at < argv.len() && argv[at] != "--" {
        let Some(count) = arity(&argv[at]) else { break };
        let value = |nth: usize| argv.get(at + nth).map(String::as_str);
        let mount = match argv[at].as_str() {
            "--bind" | "--bind-try" | "--ro-bind" | "--ro-bind-try" => value(1).zip(value(2)),
            "--ro-bind-data" => value(2).map(|dest| ("", dest)),
            "--dev" | "--proc" | "--tmpfs" => value(1).map(|dest| ("", dest)),
            _ => None,
        };
        found.extend(mount.map(|(source, dest)| ((!source.is_empty()).then_some(source), dest)));
        at += count + 1;
    }
    found
}

/// What the sandbox's first program looks at before anything else runs
/// there, once every mount is made.
#[derive(Debug, Default)]
pub struct Expected<'a> {
    /// `<device>:<number>:<path>`: what's mounted at the path.
    pub pinned: &'a [String],
    /// `<device>:<number>:<path>`: what the machine has at the path, and
    /// the sandbox may not.
    pub closed: &'a [String],
    /// What's read only.
    pub kept: &'a [String],
}

/// An error unless each path of `expected` is as it says, asked of the path
/// itself and so of whatever mount is on top there in the end: a folder
/// swapped for another as bubblewrap mounted it is never the program's, and
/// no mount opens what another closed. One in another user's folder that's
/// closed to this one is closed to the program too: root here has no more
/// rights than anyone. One that was replaced as the sandbox started, as when a
/// file is just being saved, is waited for a while: it's covered again
/// meanwhile ([`super::covers`]).
pub fn verify(expected: &Expected<'_>) -> anyhow::Result<()> {
    verify_within(expected, crate::constants::COVERED_WITHIN)
}

fn verify_within(expected: &Expected<'_>, wait: Duration) -> anyhow::Result<()> {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    use std::os::unix::fs::MetadataExt;
    let looking = |path: &str| format!("looking at {path} in the sandbox; nothing ran in it");
    let theirs = |err: &std::io::Error, path: &str| {
        err.kind() == PermissionDenied && matches!(look(Path::new(path)), Ok(Seen::Theirs))
    };
    let until = Instant::now() + wait;
    let covered = |open: &dyn Fn() -> anyhow::Result<Option<anyhow::Error>>| {
        while let Some(refusal) = open()? {
            ensure!(Instant::now() < until, refusal);
            #[expect(
                clippy::disallowed_methods,
                reason = "waits for another process's mount, which nothing in here is told of"
            )]
            std::thread::sleep(crate::constants::COVERED_LOOKS);
        }
        anyhow::Ok(())
    };
    let hidden = |path: &str| {
        let mut closed = expected.closed.iter().map(|one| identified(one));
        closed.any(|one| one.is_ok_and(|(_, at)| at == path))
    };
    for one in expected.pinned {
        let (which, path) = identified(one)?;
        let replaced = || {
            let there = match std::fs::symlink_metadata(path) {
                Err(err) if theirs(&err, path) => return Ok(None),
                there => there.with_context(|| looking(path))?,
            };
            let refusal = "was replaced while the sandbox was starting, so nothing ran in it; \
                           start it again";
            Ok(((there.dev(), there.ino()) != which).then(|| anyhow!("{path} {refusal}")))
        };
        // What hides a path is the same each time. Of any other, what's there
        // next may be another's.
        match hidden(path) {
            true => covered(&replaced)?,
            false => replaced()?.map_or(Ok(()), Err)?,
        }
    }
    for one in expected.closed {
        let (which, path) = identified(one)?;
        covered(&|| {
            let there = match std::fs::symlink_metadata(path) {
                Err(err) if err.kind() == NotFound || theirs(&err, path) => return Ok(None),
                there => there.with_context(|| looking(path))?,
            };
            if (there.dev(), there.ino()) == which {
                return Ok(Some(anyhow!(
                    "{path} is hidden from the sandbox but was open in it, so nothing ran there. \
                     That's a fault of Link's: please report it with the sandbox's settings"
                )));
            }
            // What isn't there at first is a program's to make a link of.
            let open = !(which == (0, 0) && there.is_symlink())
                && super::covers::bare(Path::new(path)).with_context(|| looking(path))?;
            Ok(open.then(|| {
                anyhow!(
                    "{path} is hidden from the sandbox and was replaced while it was starting, so \
                     nothing ran in it; start it again"
                )
            }))
        })?;
    }
    for path in expected.kept {
        covered(&|| {
            let writable = match writable(path) {
                Err(err) if err.kind() == NotFound || theirs(&err, path) => return Ok(None),
                writable => writable.with_context(|| looking(path))?,
            };
            Ok(writable.then(|| {
                anyhow!(
                    "{path} is read only to the sandbox but could be written in it, so nothing \
                     ran there. That's a fault of Link's: please report it with the sandbox's \
                     settings"
                )
            }))
        })?;
    }
    Ok(())
}

/// Waits until what the sandbox covers is watched from outside
/// ([`super::covers`]), which `fd` says, so that nothing it hides is open to a
/// program before.
pub fn watched(fd: RawFd) -> anyhow::Result<()> {
    use std::io::Read;
    ensure!(fd > 2, "what says that is descriptor {fd}");
    // SAFETY: the stage in front of bubblewrap left this open for this
    // program, and nothing else here has it.
    let mut says = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    says.read_exact(&mut [0]).context(
        "nothing watches the paths this sandbox hides, so nothing ran in it; start it again",
    )
}

/// `<device>:<number>:<path>`, read.
fn identified(one: &str) -> anyhow::Result<((u64, u64), &str)> {
    let mut parts = one.splitn(3, ':');
    let (Some(dev), Some(ino), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        anyhow::bail!("{one:?} isn't <device>:<number>:<path>");
    };
    let which = (
        dev.parse().context("a mount's device")?,
        ino.parse().context("a mount's number")?,
    );
    Ok((which, path))
}

/// Whether the mount `path` is on may be written.
fn writable(path: &str) -> std::io::Result<bool> {
    let path = CString::new(path)?;
    // SAFETY: statvfs is plain numbers, for which zero is a value.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a valid C string, and one statvfs to write.
    if unsafe { libc::statvfs(path.as_ptr(), &raw mut stat) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(stat.f_flag & libc::ST_RDONLY == 0)
}

/// A pinned source, as bubblewrap is given it. Bubblewrap mounts a
/// source by its name: it resolves `/proc/self/fd/N` to the path the
/// kernel gives the held inode, and mounts what that path reaches. A
/// source whose inode no name reaches any more (a file replaced by
/// renaming another over it, as `useradd` replaces `/etc/group`, or a
/// file an outer sandbox shows that the machine has since replaced) it
/// can't mount, and the kernel won't bind a mount from another mount
/// namespace's descriptor.
///
/// A read-only file from the machine's `/etc` is always given by its
/// contents: the machine's tools replace those by renaming at any moment
/// (`useradd`, run by a Link box's workers for every launch, replaces
/// `/etc/passwd` and `/etc/group`), so a name that reaches the held inode
/// now may reach another by the time bubblewrap resolves it.
enum Held {
    /// Reached by its name: mounted by `/proc/self/fd/N`.
    Named(File),
    /// A read-only file no name reaches: its contents, read from the
    /// held inode (`--ro-bind-data`), with its mode.
    Copied(File, u32),
    /// A folder, or a writable file, no name reaches: removed.
    Gone,
}

impl Held {
    fn of(file: File, flag: &str, source: &Path) -> std::io::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        let held = file.metadata()?;
        let at = format!("/proc/self/fd/{}", file.as_raw_fd());
        let read_only_file = held.is_file() && flag.starts_with("--ro-bind");
        let renamed_any_time = source.starts_with(crate::system::LINUX_ETC);
        // What bubblewrap does with the source: its realpath, then the
        // inode that path reaches.
        let named = || {
            std::fs::canonicalize(&at)
                .and_then(std::fs::metadata)
                .is_ok_and(|now| now.dev() == held.dev() && now.ino() == held.ino())
        };
        if !(read_only_file && renamed_any_time) && named() {
            return Ok(Self::Named(file));
        }
        if !read_only_file {
            return Ok(Self::Gone);
        }
        let read = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(&at)?;
        Ok(Self::Copied(read, held.mode()))
    }
}

/// How many of `argv`'s mounts surely put something at each place: a bind
/// that isn't optional, or data.
fn sure(argv: &[String]) -> HashMap<String, usize> {
    let mut found = HashMap::new();
    let mut at = 1;
    while at < argv.len() && argv[at] != "--" {
        let Some(count) = arity(&argv[at]) else { break }; // refused as it's pinned
        if let Some(dest) = surely(argv, at) {
            *found.entry(dest.clone()).or_default() += 1;
        }
        at += count + 1;
    }
    found
}

/// Where the option at `at` surely puts something.
fn surely(argv: &[String], at: usize) -> Option<&String> {
    let sure = matches!(argv[at].as_str(), "--bind" | "--ro-bind" | "--ro-bind-data");
    sure.then(|| argv.get(at + 2)).flatten()
}

/// How many values bubblewrap's option `flag` takes: None for one this
/// launch never gives it, which is refused.
fn arity(flag: &str) -> Option<usize> {
    Some(match flag {
        "--bind" | "--bind-try" | "--ro-bind" | "--ro-bind-try" | "--ro-bind-data" | "--setenv"
        | "--symlink" => 2,
        "--dev" | "--proc" | "--tmpfs" | "--remount-ro" | "--dir" | "--cap-drop" | "--info-fd"
        | "--block-fd" | "--cap-add" | "--chdir" | "--perms" => 1,
        "--die-with-parent"
        | "--new-session"
        | "--disable-userns"
        | "--unshare-pid"
        | "--unshare-ipc"
        | "--unshare-uts"
        | "--unshare-cgroup-try"
        | "--unshare-net"
        | "--unshare-user" => 0,
        _ => return None,
    })
}

/// Where each of bubblewrap's options is in `argv` (bubblewrap first),
/// before its `--`: refused where one is unknown or incomplete, or
/// there's no `--`.
pub fn options(argv: &[String]) -> anyhow::Result<Vec<usize>> {
    let mut at = 1;
    let mut found = Vec::new();
    while at < argv.len() && argv[at] != "--" {
        let flag = argv[at].as_str();
        let count = arity(flag).with_context(|| {
            format!("unknown sandbox mount option {flag:?}; target not started")
        })?;
        ensure!(
            at + count < argv.len(),
            "incomplete sandbox mount option {flag}"
        );
        found.push(at);
        at += count + 1;
    }
    ensure!(at < argv.len(), "sandbox mount command has no --");
    Ok(found)
}

fn open(path: &Path) -> std::io::Result<File> {
    if !path.is_absolute() {
        return Err(std::io::Error::other("a sandbox source must be absolute"));
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open("/")?;
    let mut parts = path.components().skip(1).peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(std::io::Error::other("a sandbox source must be canonical"));
        };
        let name = CString::new(name.as_encoded_bytes())?;
        let flags = libc::O_PATH
            | libc::O_NOFOLLOW
            | libc::O_CLOEXEC
            | if parts.peek().is_some() {
                libc::O_DIRECTORY
            } else {
                0
            };
        // SAFETY: an owned directory descriptor and a NUL-terminated
        // single component; the resulting descriptor is owned once.
        let fd = unsafe { libc::openat(file.as_raw_fd(), name.as_ptr(), flags) };
        if fd == -1 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: openat returned a fresh descriptor.
        file = unsafe { File::from_raw_fd(fd) };
    }
    if file.metadata()?.file_type().is_symlink() {
        return Err(std::io::Error::other(
            "a sandbox source became a symbolic link",
        ));
    }
    Ok(file)
}

use std::os::unix::fs::OpenOptionsExt;

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing covers a path again here, so none is waited for.
    fn verify(expected: &Expected<'_>) -> anyhow::Result<()> {
        verify_within(expected, Duration::ZERO)
    }

    /// More mounts than bubblewrap takes are refused with how many, never by
    /// its own word for it.
    #[test]
    fn too_many_mounts_are_refused_by_name() {
        let temp = link_test_kit::TempDir::new("too-many");
        let words = BUBBLEWRAP_WORDS / 2;
        let covers = (0..words).flat_map(|n| ["--tmpfs".to_string(), format!("/h/{n}")]);
        let bind = [
            "--bind".to_string(),
            temp.display().to_string(),
            "/a".into(),
        ];
        let rest = ["--".to_string(), "true".into()];
        let mut argv: Vec<String> = ["bwrap".to_string()]
            .into_iter()
            .chain(covers)
            .chain(bind)
            .chain(rest)
            .collect();
        let said = Pins::of(&mut argv).err().unwrap().to_string();
        assert!(
            said.contains(&format!("{} separate paths", words + 1)),
            "{said}"
        );
        // A command's own words are told apart from what it's given.
        let bind = ["--bind".into(), temp.display().to_string(), "/a".into()];
        let inside = ["--", "/lnk-sandbox", "confine", "--", "echo", "--"].map(str::to_string);
        let mut argv: Vec<String> = ["bwrap".to_string()]
            .into_iter()
            .chain(bind)
            .chain(inside)
            .chain((0..BUBBLEWRAP_WORDS).map(|n| n.to_string()))
            .collect();
        let said = Pins::of(&mut argv).err().unwrap().to_string();
        let own = format!("the command is {} words long", BUBBLEWRAP_WORDS + 2);
        assert!(said.contains(&own), "{said}");
    }

    /// What's in another user's folder that's closed to this one is closed
    /// to the program too, so nothing there stops a start; in one of this
    /// user's own, it could be opened again, so that's refused.
    #[test]
    fn a_folder_closed_to_the_program_is_closed_unless_its_the_runners() {
        use std::os::unix::fs::PermissionsExt;
        if !link_test_kit::gate::ordinary() {
            return;
        }
        let temp = link_test_kit::TempDir::new("sandbox-closed-whose");
        let mine = temp.join("mine");
        std::fs::create_dir_all(mine.join("in")).unwrap();
        let mode = |bits| std::fs::set_permissions(&mine, std::fs::Permissions::from_mode(bits));
        mode(0o000).unwrap();
        let looked = |at: &Path| {
            let one = [format!("1:1:{}", at.display())];
            let kept = [at.display().to_string()];
            let none = Expected::default;
            let closed = verify(&Expected {
                closed: &one,
                ..none()
            });
            let kept = verify(&Expected {
                kept: &kept,
                ..none()
            });
            (closed.is_ok(), kept.is_ok())
        };
        // Root's home, which most machines close to everyone else.
        let theirs = looked(Path::new("/root/lnk-test-any"));
        let own = looked(&mine.join("in"));
        mode(0o755).unwrap();
        assert_eq!((theirs, own), ((true, true), (false, false)));
    }

    /// Each mount of an opened folder is told to the first program inside,
    /// which runs nothing where another is there: one swapped as it was
    /// mounted. What a later mount covers can't be looked at, so isn't.
    #[test]
    fn a_mount_that_isnt_what_was_opened_is_refused_inside() {
        let temp = link_test_kit::TempDir::new("sandbox-source-told");
        let temp = temp.canonicalize().unwrap();
        let [kept, hidden, moved] = ["kept", "over/hidden", "moved"].map(|name| temp.join(name));
        for folder in [&kept, &hidden] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let text = |path: &Path| path.display().to_string();
        let mut argv: Vec<String> = [
            "bwrap",
            "--bind",
            &text(&hidden),
            &text(&hidden),
            "--tmpfs",
            &text(&temp.join("over")),
            "--bind-try",
            &text(&kept),
            &text(&kept),
            "--",
            "/lnk-sandbox",
            "confine",
            "--only",
            "--",
            "sh",
        ]
        .map(String::from)
        .to_vec();
        let _pins = Pins::of(&mut argv).unwrap();
        let first = argv.iter().position(|a| a == "confine").unwrap() + 1;
        let told = &argv[first..];
        assert_eq!(
            (&told[0][..], &told[2][..]),
            ("--pinned", "--only"),
            "{told:?}"
        );
        assert!(told[1].ends_with(&text(&kept)), "{told:?}");
        let pinned = [told[1].clone()];
        verify(&Expected {
            pinned: &pinned,
            ..Expected::default()
        })
        .unwrap();
        std::fs::rename(&kept, &moved).unwrap();
        assert!(
            verify(&Expected {
                pinned: &pinned,
                ..Expected::default()
            })
            .is_err()
        );
        std::os::unix::fs::symlink(&moved, &kept).unwrap();
        assert!(
            verify(&Expected {
                pinned: &pinned,
                ..Expected::default()
            })
            .is_err()
        );
        std::fs::remove_file(&kept).unwrap();
        std::fs::create_dir(&kept).unwrap();
        let said = verify(&Expected {
            pinned: &pinned,
            ..Expected::default()
        })
        .unwrap_err()
        .to_string();
        assert!(said.contains("start it again"), "{said}");
    }

    /// What the policy closes or keeps read only is asked of the path, so a
    /// mount that covers one is seen, whichever it is.
    #[test]
    fn what_is_open_that_should_be_closed_is_refused_inside() {
        use std::os::unix::fs::MetadataExt;
        let temp = link_test_kit::TempDir::new("sandbox-on-top");
        let temp = temp.canonicalize().unwrap();
        let text = |path: &Path| path.display().to_string();
        let gone = text(&temp.join("gone"));
        let there = temp.metadata().unwrap();
        let machines = [format!(
            "{}:{}:{}",
            there.dev(),
            there.ino(),
            temp.display()
        )];
        let closed = |closed: &[String]| {
            let looked = verify(&Expected {
                closed,
                ..Expected::default()
            });
            looked.map_err(|err| err.to_string())
        };
        let said = closed(&machines).unwrap_err();
        assert!(said.contains("was open in it"), "{said}");
        // Another in its place that nothing covers: replaced meanwhile.
        for number in ["1:1", "0:0"] {
            let said = closed(&[format!("{number}:{}", temp.display())]).unwrap_err();
            assert!(said.contains("start it again"), "{said}");
        }
        let link = temp.join("link");
        std::os::unix::fs::symlink("gone", &link).unwrap();
        // One that shows a mount, one that's gone, and a program's own link.
        closed(&["1:1:/proc".into(), format!("1:1:{gone}")]).unwrap();
        closed(&[format!("0:0:{gone}"), format!("0:0:{}", link.display())]).unwrap();
        let kept = |path: &str| {
            verify(&Expected {
                kept: &[path.to_string()],
                ..Expected::default()
            })
        };
        assert!(kept(&text(&temp)).is_err(), "it can be written");
        kept(&gone).unwrap();
    }

    #[test]
    fn a_source_is_pinned_and_links_at_every_depth_are_refused() {
        let temp = link_test_kit::TempDir::new("sandbox-source-pins");
        let temp = temp.canonicalize().unwrap();
        let folder = temp.join("grant");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("value"), "granted").unwrap();
        let pinned = open(&folder.join("value")).unwrap();
        std::fs::rename(&folder, temp.join("moved")).unwrap();
        std::os::unix::fs::symlink(temp.join("moved"), &folder).unwrap();
        assert!(open(&folder).is_err());
        assert!(open(&folder.join("value")).is_err());
        assert_eq!(
            std::fs::read_to_string(format!("/proc/self/fd/{}", pinned.as_raw_fd())).unwrap(),
            "granted"
        );
    }

    #[test]
    fn a_source_no_name_reaches_is_copied_when_read_only_and_gone_otherwise() {
        use std::io::Read;
        let temp = link_test_kit::TempDir::new("sandbox-source-unnamed");
        let temp = temp.canonicalize().unwrap();
        let file = temp.join("group");
        std::fs::write(&file, "before").unwrap();
        let folder = temp.join("folder");
        std::fs::create_dir(&folder).unwrap();
        let dest = Path::new("/home/group");
        assert!(matches!(
            Held::of(open(&file).unwrap(), "--ro-bind", dest).unwrap(),
            Held::Named(_)
        ));
        let (pinned, pinned_folder) = (open(&file).unwrap(), open(&folder).unwrap());
        // Replaced as `useradd` replaces `/etc/group`, and removed.
        std::fs::write(temp.join("group.new"), "after").unwrap();
        std::fs::rename(temp.join("group.new"), &file).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        let Held::Copied(mut read, _) =
            Held::of(pinned.try_clone().unwrap(), "--ro-bind", dest).unwrap()
        else {
            panic!("a replaced read-only file is copied");
        };
        let mut text = String::new();
        read.read_to_string(&mut text).unwrap();
        assert_eq!(text, "before");
        assert!(matches!(
            Held::of(pinned, "--bind", dest).unwrap(),
            Held::Gone
        ));
        assert!(matches!(
            Held::of(pinned_folder, "--ro-bind-try", dest).unwrap(),
            Held::Gone
        ));
    }

    #[test]
    fn a_read_only_file_in_etc_is_copied_though_its_name_reaches_it() {
        let temp = link_test_kit::TempDir::new("sandbox-source-etc");
        let temp = temp.canonicalize().unwrap();
        let file = temp.join("passwd");
        std::fs::write(&file, "root:x:0:0").unwrap();
        let folder = temp.join("ld.so.conf.d");
        std::fs::create_dir(&folder).unwrap();
        let etc = Path::new(crate::system::LINUX_ETC);
        assert!(matches!(
            Held::of(open(&file).unwrap(), "--ro-bind", &etc.join("passwd")).unwrap(),
            Held::Copied(..)
        ));
        // Only a read-only file: a folder there, or a writable file, is
        // mounted by its name as anywhere else.
        assert!(matches!(
            Held::of(
                open(&folder).unwrap(),
                "--ro-bind",
                &etc.join("ld.so.conf.d")
            )
            .unwrap(),
            Held::Named(_)
        ));
        assert!(matches!(
            Held::of(open(&file).unwrap(), "--bind", &etc.join("passwd")).unwrap(),
            Held::Named(_)
        ));
        // A file of Link's own mounted at `/etc` (the sandbox's
        // resolv.conf) isn't the machine's: mounted by its name.
        assert!(matches!(
            Held::of(open(&file).unwrap(), "--ro-bind", &file).unwrap(),
            Held::Named(_)
        ));
    }

    #[test]
    fn a_mount_a_later_one_covers_is_left_out() {
        let temp = link_test_kit::TempDir::new("sandbox-source-covered");
        let temp = temp.canonicalize().unwrap();
        let (machine, own) = (temp.join("hosts"), temp.join("own-hosts"));
        std::fs::write(&machine, "machine").unwrap();
        std::fs::write(&own, "own").unwrap();
        let (machine, own) = (machine.display().to_string(), own.display().to_string());
        let mut argv: Vec<String> = [
            "bwrap",
            "--ro-bind",
            &machine,
            "/etc/hosts",
            "--ro-bind-try",
            &own,
            "/x",
            "--ro-bind",
            &own,
            "/etc/hosts",
            "--",
            "sh",
        ]
        .map(String::from)
        .to_vec();
        let _pins = Pins::of(&mut argv).unwrap();
        assert_eq!(
            argv.iter().filter(|a| *a == "/etc/hosts").count(),
            1,
            "{argv:?}"
        );
        // An optional one covers nothing: the earlier mount stays.
        let mut argv: Vec<String> = [
            "bwrap",
            "--ro-bind",
            &machine,
            "/x",
            "--ro-bind-try",
            &own,
            "/x",
            "--",
            "sh",
        ]
        .map(String::from)
        .to_vec();
        let _pins = Pins::of(&mut argv).unwrap();
        assert_eq!(argv.iter().filter(|a| *a == "/x").count(), 2, "{argv:?}");
    }

    #[test]
    fn absent_optional_mounts_are_removed_and_only_options_are_parsed() {
        let temp = link_test_kit::TempDir::new("sandbox-source-options");
        let missing = temp.join("missing").display().to_string();
        let mut argv: Vec<_> = [
            "bwrap",
            "--setenv",
            "VALUE",
            "--bind",
            "--bind-try",
            &missing,
            "/missing",
            "--",
            "--bind",
            "/target",
            "/target",
        ]
        .map(String::from)
        .into();
        let _pins = Pins::of(&mut argv).unwrap();
        assert_eq!(
            argv,
            [
                "bwrap", "--setenv", "VALUE", "--bind", "--", "--bind", "/target", "/target"
            ]
        );
        assert!(Pins::of(&mut vec!["bwrap".into(), "--unknown".into(), "--".into()]).is_err());
    }
}
