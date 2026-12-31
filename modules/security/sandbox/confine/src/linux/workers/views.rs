//! Pinned state clones and the temporary namespace that maps ownership.

use std::collections::BTreeSet;
use std::ffi::CString;
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};

use anyhow::ensure;
use link_sandbox_contract::box_workers::Controller;

use super::account::Account;

/// Never recursively remove a directory that held a mount: detach each
/// private clone first, then remove only its empty mount point.
pub(super) struct Views {
    pub(super) dir: PathBuf,
    pub(super) paths: Vec<PathBuf>,
}

impl Views {
    pub(super) fn existing(dir: PathBuf) -> anyhow::Result<Self> {
        let paths = match std::fs::read_dir(&dir) {
            Ok(entries) => entries
                .map(|entry| entry.map(|e| e.path()))
                .collect::<Result<Vec<_>, _>>()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self { dir, paths })
    }

    pub(super) fn clean(&mut self) -> anyhow::Result<()> {
        use std::os::unix::ffi::OsStrExt;
        while let Some(path) = self.paths.last() {
            let text = CString::new(path.as_os_str().as_bytes())?;
            // SAFETY: this mount is a clone in this launcher's private namespace.
            if unsafe { libc::umount2(text.as_ptr(), libc::MNT_DETACH) } != 0 {
                let error = std::io::Error::last_os_error();
                ensure!(
                    matches!(error.raw_os_error(), Some(libc::EINVAL | libc::ENOENT)),
                    "detaching a worker mount: {error}"
                );
            }
            match std::fs::symlink_metadata(path) {
                Ok(meta) if meta.is_dir() => std::fs::remove_dir(path)?,
                Ok(_) => std::fs::remove_file(path)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            self.paths.pop();
        }
        match std::fs::remove_dir(&self.dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

impl Drop for Views {
    fn drop(&mut self) {
        if let Err(err) = self.clean() {
            link_format::aside(
                link_format::Report::warning(link_format::sentence!(
                    "Worker mount cleanup failed."
                ))
                .why(link_format::Prose::from(link_format::Sentence::adopt(
                    &format!("{err:#}"),
                ))),
            );
        }
    }
}

#[repr(C)]
struct OpenHow {
    flags: u64,
    mode: u64,
    resolve: u64,
}

pub(super) fn source(path: &Path) -> std::io::Result<File> {
    use std::os::unix::ffi::OsStrExt;
    let path = CString::new(path.as_os_str().as_bytes())?;
    let how = OpenHow {
        flags: (libc::O_PATH | libc::O_CLOEXEC) as u64,
        mode: 0,
        resolve: 0x02 | 0x04,
    };
    // SAFETY: the path and open_how outlive the syscall. No links or magic links.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            path.as_ptr(),
            &how,
            std::mem::size_of_val(&how),
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: a new descriptor, owned by nothing else.
    Ok(unsafe { File::from_raw_fd(fd as i32) })
}

fn pipe() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: pipe2 fills two descriptors, exclusively owned from here.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

/// A short-lived namespace maker. Never runs user code or joins the worker.
struct NamespaceChild {
    pid: i32,
    hold: Option<OwnedFd>,
}
impl Drop for NamespaceChild {
    fn drop(&mut self) {
        self.hold.take();
        // SAFETY: this direct child is unreaped, so its PID cannot be reused.
        unsafe {
            libc::kill(self.pid, libc::SIGKILL);
            while libc::waitpid(self.pid, std::ptr::null_mut(), 0) < 0 {
                if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                    break;
                }
            }
        }
    }
}

pub(super) fn mapping(controller: &Controller, account: &Account) -> anyhow::Result<File> {
    use std::io::Read;
    let (ready_read, ready_write) = pipe()?;
    let (hold_read, hold_write) = pipe()?;
    // Keep this direct child unreaped until its guard waits for it, even
    // when a caller inherited an ignored SIGCHLD disposition.
    ensure!(
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_DFL) } != libc::SIG_ERR,
        "resetting child reaping"
    );
    // SAFETY: the launcher is single threaded. The child uses only raw
    // syscalls, no allocator, stdio, locks or workload-selected program.
    let pid = unsafe { libc::fork() };
    ensure!(
        pid >= 0,
        "making an identity namespace: {}",
        std::io::Error::last_os_error()
    );
    if pid == 0 {
        unsafe {
            libc::close(ready_read.as_raw_fd());
            libc::close(hold_write.as_raw_fd());
            let error = if libc::unshare(libc::CLONE_NEWUSER) == 0 {
                0i32
            } else {
                *libc::__errno_location()
            };
            libc::write(ready_write.as_raw_fd(), (&error as *const i32).cast(), 4);
            libc::close(ready_write.as_raw_fd());
            let mut byte = 0u8;
            libc::read(hold_read.as_raw_fd(), (&mut byte as *mut u8).cast(), 1);
            libc::_exit(0);
        }
    }
    let _child = NamespaceChild {
        pid,
        hold: Some(hold_write),
    };
    drop((ready_write, hold_read));
    let mut error = [0u8; 4];
    File::from(ready_read).read_exact(&mut error)?;
    let error = i32::from_ne_bytes(error);
    ensure!(
        error == 0,
        "creating an identity namespace: {}",
        std::io::Error::from_raw_os_error(error)
    );
    let (uids, gids) = maps(controller, account.uid, &account.groups);
    std::fs::write(format!("/proc/{pid}/uid_map"), uids)?;
    std::fs::write(format!("/proc/{pid}/setgroups"), "deny")?;
    std::fs::write(format!("/proc/{pid}/gid_map"), gids)?;
    Ok(File::open(format!("/proc/{pid}/ns/user"))?)
}

/// The view's user and group maps, as `/proc/<pid>/uid_map` and `gid_map`
/// take them: in a mount idmap the stored ID maps down to the exposed host
/// ID, so the controller's inodes are the worker's (`uid`, `groups`).
/// Root's stay root's, as they are outside: unmapped, they'd show as the
/// overflow ID, and a program that trusts a folder only when it's root's,
/// as X trusts its sockets' `/tmp/.X11-unix`, would refuse it (a desktop
/// on a Google Cloud box once said "Cannot establish any listening
/// sockets"). A root controller, or one in root's
/// group, has its own line instead.
fn maps(controller: &Controller, uid: u32, groups: &[(String, u32)]) -> (String, String) {
    let mut uids = String::new();
    if controller.uid != 0 {
        uids.push_str("0 0 1\n");
    }
    uids.push_str(&format!("{} {uid} 1\n", controller.uid));
    let mut gids = String::new();
    if !controller.groups.contains(&0) {
        gids.push_str("0 0 1\n");
    }
    for (from, (_, to)) in controller.groups.iter().zip(groups) {
        gids.push_str(&format!("{from} {to} 1\n"));
    }
    (uids, gids)
}

pub(super) fn mapped(source: File, at: &Path, mapping: Option<&File>) -> anyhow::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    if source.metadata()?.is_dir() {
        std::fs::create_dir(at)?;
    } else {
        File::create(at)?;
    }
    let at = CString::new(at.as_os_str().as_bytes())?;
    // SAFETY: clone this pinned inode, never reopen its pathname. A detached
    // clone owns its mount until move_mount, or closes on every error.
    let tree = unsafe {
        libc::syscall(
            libc::SYS_open_tree,
            source.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH | libc::AT_RECURSIVE | 1 | libc::O_CLOEXEC,
        )
    };
    ensure!(
        tree >= 0,
        "cloning worker state: {}",
        std::io::Error::last_os_error()
    );
    let tree = unsafe { OwnedFd::from_raw_fd(tree as i32) };
    if let Some(mapping) = mapping {
        #[repr(C)]
        struct Attributes {
            set: u64,
            clear: u64,
            propagation: u64,
            userns: u64,
        }
        let attributes = Attributes {
            set: 0x0010_0000,
            clear: 0,
            propagation: 0,
            userns: mapping.as_raw_fd() as u64,
        };
        ensure!(
            unsafe {
                libc::syscall(
                    libc::SYS_mount_setattr,
                    tree.as_raw_fd(),
                    c"".as_ptr(),
                    libc::AT_EMPTY_PATH | libc::AT_RECURSIVE,
                    &attributes,
                    std::mem::size_of_val(&attributes),
                )
            } == 0,
            "the filesystem cannot map worker identities; no work was run: {}",
            std::io::Error::last_os_error()
        );
    }
    // SAFETY: attach only the successfully prepared clone in this private NS.
    ensure!(
        unsafe {
            libc::syscall(
                libc::SYS_move_mount,
                tree.as_raw_fd(),
                c"".as_ptr(),
                libc::AT_FDCWD,
                at.as_ptr(),
                4, /* MOVE_MOUNT_F_EMPTY_PATH */
            )
        } == 0,
        "attaching worker state: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

/// An empty folder at `at` of the worker's alone (0700): its home, or
/// what covers one of the controller's own folders ([`covers`]).
pub(super) fn empty(at: &Path, account: &Account) -> anyhow::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    std::fs::create_dir(at)?;
    let path = CString::new(at.as_os_str().as_bytes())?;
    let options = CString::new(format!(
        "uid={},gid={},mode=0700",
        account.uid, account.groups[0].1
    ))?;
    // SAFETY: a new private namespace mount; every argument lives through it.
    ensure!(
        unsafe {
            libc::mount(
                c"tmpfs".as_ptr(),
                path.as_ptr(),
                c"tmpfs".as_ptr(),
                libc::MS_NOSUID | libc::MS_NODEV,
                options.as_ptr().cast(),
            )
        } == 0,
        "creating an empty folder of the worker's: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

/// The folders bubblewrap's `--tmpfs` in `argv` covers that are the
/// controller's own, in order: each but the folders every program shares
/// fresh ([`crate::system::LINUX_EPHEMERAL`]) and the system's own covers
/// (`/etc`, root's `/sys` and other programs' sockets), and root's
/// installed programs, where the launcher is bound for bubblewrap to start
/// as root with no capability that crosses a folder of the worker's alone.
/// Rootless, a cover is the controller's and the program writes in it (the
/// runtime folder's locks among what it makes); a worker stands in for the
/// controller, so each is an empty folder of the worker's ([`empty`]),
/// never root's.
pub(super) fn covers(argv: &[String]) -> Vec<PathBuf> {
    let programs = link_files::layout::SystemRoot::Exec.path();
    let system = |path: &str| {
        shared(path)
            || path == crate::system::LINUX_ETC
            || crate::system::LINUX_ROOT_ONLY.contains(&path)
            || crate::system::LINUX_SYSTEM_SOCKETS.contains(&path)
            || Path::new(path) == programs
    };
    let mut covers: Vec<PathBuf> = Vec::new();
    for pair in argv.windows(2) {
        if pair[0] == "--tmpfs"
            && !system(&pair[1])
            && !covers.iter().any(|c| *c == Path::new(&pair[1]))
        {
            covers.push(PathBuf::from(&pair[1]));
        }
    }
    covers
}

/// Whether `path` is a folder every program in the sandbox writes, fresh
/// ([`crate::system::LINUX_EPHEMERAL`]'s `--tmpfs`).
fn shared(path: &str) -> bool {
    crate::system::LINUX_EPHEMERAL
        .iter()
        .any(|dir| dir.flag == "--tmpfs" && dir.at == path)
}

/// Create traversable synthetic parents before binds. `--dir` never changes
/// the permissions of an existing directory, including a mounted state inode.
/// Each of `covers`, a controller's folder bubblewrap would cover with
/// root's tmpfs, is bound from its view, an empty folder of the worker's.
/// A parent is made once, until a mount covers it: bubblewrap reads only so
/// many words.
pub(super) fn directories(argv: &[String], covers: &[(PathBuf, PathBuf)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut made = BTreeSet::new();
    let mut i = 0;
    while i < argv.len() {
        if matches!(
            argv[i].as_str(),
            "--bind" | "--ro-bind" | "--bind-try" | "--ro-bind-try"
        ) {
            let path = Path::new(&argv[i + 2]);
            parents(path, &mut made, &mut out);
            out.extend_from_slice(&argv[i..i + 3]);
            covered(path, &mut made);
            if !argv[i].ends_with("-try") {
                made.insert(path.to_path_buf());
            }
            i += 3;
        } else if argv[i] == "--tmpfs" {
            let path = Path::new(&argv[i + 1]);
            if let Some((original, view)) = covers.iter().find(|(original, _)| original == path) {
                // A bind's missing parent is made 0700, root's: the
                // worker couldn't cross it into its folder.
                parents(original, &mut made, &mut out);
                out.extend([
                    "--bind".into(),
                    view.display().to_string(),
                    original.display().to_string(),
                ]);
            } else {
                if shared(&argv[i + 1]) {
                    out.extend(["--perms".into(), "1777".into()]);
                }
                out.extend_from_slice(&argv[i..i + 2]);
            }
            covered(path, &mut made);
            made.insert(path.to_path_buf());
            i += 2;
        } else {
            out.push(argv[i].clone());
            i += 1;
        }
    }
    out
}

/// `--dir` for each of `path`'s parents but `/` that isn't in `made` yet,
/// outermost first, each 0755: bubblewrap makes a bind's missing parent 0700.
fn parents(path: &Path, made: &mut BTreeSet<PathBuf>, out: &mut Vec<String>) {
    let parents: Vec<_> = path
        .ancestors()
        .skip(1)
        .filter(|p| *p != Path::new("/"))
        .collect();
    for parent in parents.into_iter().rev() {
        if made.insert(parent.to_path_buf()) {
            out.extend([
                "--perms".into(),
                "0755".into(),
                "--dir".into(),
                parent.display().to_string(),
            ]);
        }
    }
}

/// Leaves out of `made` what a mount at `path` covers: it, and all in it.
fn covered(path: &Path, made: &mut BTreeSet<PathBuf>) {
    let under: Vec<PathBuf> = made
        .range(path.to_path_buf()..)
        .take_while(|at| at.starts_with(path))
        .cloned()
        .collect();
    for at in under {
        made.remove(&at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, symlink};

    /// The view keeps root's inodes root's, beside the controller's made
    /// the worker's: X refuses a sockets folder that isn't root's or its
    /// own, so Xvfb on an ordinary box couldn't listen in `/tmp/.X11-unix`
    /// ("Cannot establish any listening sockets"). A root controller keeps only its own line, as
    /// two lines can't map one ID.
    #[test]
    fn roots_inodes_stay_roots_in_a_worker_s_view() {
        let controller = Controller {
            uid: 1000,
            gid: 1000,
            groups: vec![1000, 27],
        };
        let groups = [("w1".to_string(), 60001), ("w2".to_string(), 60002)];
        let (uids, gids) = maps(&controller, 60000, &groups);
        assert_eq!(uids, "0 0 1\n1000 60000 1\n");
        assert_eq!(gids, "0 0 1\n1000 60001 1\n27 60002 1\n");
        let root = Controller {
            uid: 0,
            gid: 0,
            groups: vec![0],
        };
        let (uids, gids) = maps(&root, 60000, &groups[..1]);
        assert_eq!(uids, "0 60000 1\n");
        assert_eq!(gids, "0 60001 1\n");
    }

    #[test]
    fn state_sources_are_pinned_and_links_are_refused() {
        let temp = link_test_kit::TempDir::new("worker-source");
        let path = temp.join("state");
        std::fs::write(&path, "original").unwrap();
        let pinned = source(&path).unwrap();
        std::fs::rename(&path, temp.join("old")).unwrap();
        std::fs::write(&path, "replacement").unwrap();
        assert_ne!(
            pinned.metadata().unwrap().ino(),
            source(&path).unwrap().metadata().unwrap().ino()
        );
        symlink(&path, temp.join("link")).unwrap();
        assert!(source(&temp.join("link")).is_err());
        symlink(&*temp, temp.join("parent")).unwrap();
        assert!(source(&temp.join("parent/state")).is_err());
    }

    /// Rootless, a folder bubblewrap covers is the controller's, so the
    /// program makes its locks in Link's runtime folder: a worker gets
    /// each such cover as an empty folder of its own, never root's, while
    /// the folders every program shares stay fresh and open to all, and
    /// the system's covers stay root's.
    #[test]
    fn a_controllers_covered_folders_are_the_workers_own() {
        let argv = [
            "bwrap",
            "--tmpfs",
            "/run",
            "--tmpfs",
            "/etc",
            "--tmpfs",
            "/sys/kernel",
            "--tmpfs",
            "/run/user/1000/lnk",
            "--tmpfs",
            "/home/c/.lnk/safe",
        ]
        .map(str::to_string);
        let covered = covers(&argv);
        assert_eq!(
            covered,
            [
                PathBuf::from("/run/user/1000/lnk"),
                PathBuf::from("/home/c/.lnk/safe")
            ]
        );
        let views: Vec<_> = covered
            .into_iter()
            .enumerate()
            .map(|(n, c)| (c, PathBuf::from(format!("/runtime/empty-{n}"))))
            .collect();
        let args = directories(&argv, &views);
        let has = |want: &[&str]| args.windows(want.len()).any(|w| w == want);
        assert!(has(&["--perms", "1777", "--tmpfs", "/run"]), "{args:?}");
        assert!(
            has(&["--tmpfs", "/etc"]) && has(&["--tmpfs", "/sys/kernel"]),
            "{args:?}"
        );
        assert!(
            has(&["--perms", "0755", "--dir", "/run/user/1000"]),
            "{args:?}"
        );
        assert!(
            has(&["--bind", "/runtime/empty-0", "/run/user/1000/lnk"]),
            "{args:?}"
        );
        assert!(
            has(&["--bind", "/runtime/empty-1", "/home/c/.lnk/safe"]),
            "{args:?}"
        );
        assert!(!has(&["--tmpfs", "/run/user/1000/lnk"]), "{args:?}");
    }

    /// Root's installed programs, hidden by a `--tmpfs` like the
    /// controller's, hold the launcher bubblewrap starts first, as root
    /// with only `CAP_SETUID` and `CAP_SETGID`: no capability crosses a
    /// folder of the worker's alone (0700), so their cover stays root's
    /// open one, or every worker's start is "bwrap: execvp
    /// /usr/local/lib/lnk/lnk-sandbox: Permission denied".
    #[test]
    fn roots_programs_cover_stays_roots_for_the_launcher() {
        let programs = link_files::layout::SystemRoot::Exec.path();
        let programs = programs.display().to_string();
        let argv = [
            "bwrap",
            "--tmpfs",
            "/home/c/.lnk/exec",
            "--tmpfs",
            &programs,
        ]
        .map(str::to_string);
        let covered = covers(&argv);
        assert_eq!(covered, [PathBuf::from("/home/c/.lnk/exec")]);
        let views = [(covered[0].clone(), PathBuf::from("/runtime/empty-0"))];
        let args = directories(&argv, &views);
        let has = |want: &[&str]| args.windows(want.len()).any(|w| w == want);
        assert!(has(&["--tmpfs", &programs]), "{args:?}");
        assert!(
            !args
                .windows(3)
                .any(|w| w[0] == "--bind" && w[2] == programs),
            "{args:?}"
        );
    }

    /// The folders above a mount are made once, or a few hundred mounts are
    /// more words than bubblewrap reads; and again once a later mount
    /// covers them.
    #[test]
    fn the_folders_above_a_mount_are_made_once() {
        let mounts = |rest: &[&str]| {
            let argv: Vec<String> = [
                &["bwrap", "--ro-bind", "/view-0", "/work/app/a/one"],
                &["--ro-bind", "/view-1", "/work/app/a/two"][..],
                rest,
                &["--ro-bind", "/view-2", "/work/app/a/three"],
            ]
            .concat()
            .into_iter()
            .map(str::to_string)
            .collect();
            let args = directories(&argv, &[]);
            let made = args.windows(2).filter(|pair| pair[0] == "--dir");
            made.map(|pair| pair[1].clone()).collect::<Vec<_>>()
        };
        let once = ["/work", "/work/app", "/work/app/a"];
        assert_eq!(mounts(&[]), once);
        let twice = [&once[..], &once[1..]].concat();
        assert_eq!(mounts(&["--tmpfs", "/work"]), twice);
        // What isn't there yet is made by no optional mount of it.
        let optional = ["--bind-try", "/gone", "/work/app/a"];
        assert_eq!(mounts(&optional), [&once[..], &once[2..]].concat());
    }

    #[test]
    fn synthetic_parents_are_created_before_binds_without_chmod() {
        let argv = [
            "bwrap",
            "--tmpfs",
            "/home/c",
            "--ro-bind",
            "/view",
            "/work/private/file",
        ]
        .map(str::to_string);
        let args = directories(
            &argv,
            &[(PathBuf::from("/home/c"), PathBuf::from("/runtime/home"))],
        );
        assert_eq!(
            args,
            [
                "bwrap",
                "--perms",
                "0755",
                "--dir",
                "/home",
                "--bind",
                "/runtime/home",
                "/home/c",
                "--perms",
                "0755",
                "--dir",
                "/work",
                "--perms",
                "0755",
                "--dir",
                "/work/private",
                "--ro-bind",
                "/view",
                "/work/private/file"
            ]
        );
        assert!(!args.iter().any(|a| a == "--chmod"));
    }
}
