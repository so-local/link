//! What a sandbox runs, seen as each program starts (Linux).
//!
//! `sandbox confine`, first inside the sandbox, installs a seccomp filter
//! that hands it each `execve` and `execveat` ([`crate::linux::seccomp::listen`]),
//! starts the program as its child, and stays to watch: it reads which
//! file each call names and lets the call go on as it was
//! (`SECCOMP_USER_NOTIF_FLAG_CONTINUE`). Landlock decides what runs, but
//! for one thing it can't tell, a script from a compiled program: with
//! `[commands]` listing programs, Landlock opens the folders the sandbox
//! writes, and this refuses every file there that isn't a script
//! ([`Scripts`]). The rest it only reports:
//!
//! - with `[commands]` listing programs, each program the list refuses,
//!   by name, with its fix ([`Watch::Refusals`]);
//! - for `lnk sandbox learn`, every program started, to a file
//!   descriptor the run was given ([`Watch::Learn`]).
//!
//! With `[commands]` listing programs, it also makes every memory file
//! (`memfd_create`) one that can never be run: a program
//! copied into one is in no folder for Landlock to judge, and would run
//! through `/proc/self/fd`. The memory is still the program's to map
//! executable (a JIT); only running it as a program is closed.
//! When sealing support or this listener is unavailable, the base
//! seccomp filter refuses memory file creation instead.
//!
//! The path is read from the calling program's memory before the call
//! goes on, so a program can show it one file and run another (it
//! changes the path or the file in between), and one that keeps its memory
//! from being read (it set itself non-dumpable, as `ssh-agent` does) isn't
//! seen. That misleads the report, and lets a program set on it start a
//! compiled file it wrote, in the same sandbox, so it reaches nothing the
//! loader (`ld.so ./x`) doesn't; it never runs a file outside the folders
//! the sandbox writes. Any other file the watch can't tell is refused.

use std::collections::BTreeSet;
use std::io::Write;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;

use super::caller::{Caller, Found, Kind, read_from, read_path};
pub use crate::programs::{Learned, allows, interpreter, learned};

/// The variable naming the file descriptor `lnk sandbox learn` reads the
/// programs started from: one line each, the path as the program gave
/// it, a tab, and the file it is.
pub const LEARN_FD: &str = "LNK_SANDBOX_LEARN_FD";

/// The most refusals said in one run: a program trying many can't flood
/// its own terminal or an agent's log with them.
const MOST_SAID: usize = 50;

/// The folders the sandbox writes, open to scripts alone: one runs where
/// its interpreter may, since the interpreter would run it by its path
/// anyway, and nothing else there does.
#[derive(Clone, Debug, Default)]
pub struct Scripts {
    /// The folders, resolved.
    pub folders: Vec<PathBuf>,
    /// The programs that may run, a file of the folders among them or not.
    pub programs: Vec<PathBuf>,
}

impl Scripts {
    /// Whether `found` is a script of the folders.
    fn script(&self, found: &Found) -> bool {
        let of = |folder: &PathBuf| found.started.file.starts_with(folder);
        matches!(found.kind, Kind::Script(_)) && self.folders.iter().any(of)
    }

    /// Whether `found` may not run: neither one that's listed, nor a
    /// script. Landlock refuses it too, but in the folders open to scripts.
    fn refuses(&self, found: &Found) -> bool {
        found.kind == Kind::Other && !allows(&self.programs, &found.started.file)
    }
}

/// What to do with each program started.
pub enum Watch {
    /// Say which of them `programs` (files, or folders of them) refuses,
    /// and why for one in a folder of `written`, where no program runs.
    Refusals {
        programs: Vec<PathBuf>,
        written: Vec<PathBuf>,
    },
    /// Write each, and the interpreters a script starts with, to this file.
    Learn(std::fs::File),
}

/// A program a call starts: the path as it was given (absolute), and the
/// file it is, every link resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Started {
    pub given: PathBuf,
    pub file: PathBuf,
}

/// How many threads take the execs the listener hands over, each one
/// whole, from the call to its report: programs starting at once wait on
/// none but their own.
const RECEIVERS: usize = 4;

/// What [`answer`] reports to, shared by the receiving threads of one
/// [`supervise`]: the watch and the refusals said so far, and the execs
/// taken and not yet reported.
struct Reports {
    said: std::sync::Mutex<(Watch, BTreeSet<PathBuf>)>,
    scripts: Scripts,
    /// One is counted before it's let go on, so before its program can
    /// fail and the child exit: once the child has, [`Reports::settled`]
    /// waits for this to be none, and every refusal it made is said
    /// before the sandbox ends.
    in_flight: std::sync::Mutex<usize>,
    reported: std::sync::Condvar,
}

impl Reports {
    fn new(watch: Watch, scripts: Scripts) -> Self {
        Reports {
            scripts,
            said: std::sync::Mutex::new((watch, BTreeSet::new())),
            in_flight: std::sync::Mutex::new(0),
            reported: std::sync::Condvar::new(),
        }
    }

    /// An exec taken: in flight until the guard is dropped.
    fn taken(&self) -> InFlight<'_> {
        *self.in_flight.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        InFlight(self)
    }

    /// Waits until every exec taken has been reported, a few seconds at
    /// most (a report never takes that long; a stuck one doesn't hold the
    /// sandbox open).
    fn settled(&self) {
        let count = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self
            .reported
            .wait_timeout_while(count, std::time::Duration::from_secs(5), |n| *n > 0);
    }
}

/// One exec in [`Reports::in_flight`], until it's dropped.
struct InFlight<'a>(&'a Reports);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        let mut count = self.0.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        *count -= 1;
        self.0.reported.notify_all();
    }
}

/// Watches `child` until it exits, answering every exec its listener
/// (from [`crate::linux::seccomp::listen`]) hands over, on [`RECEIVERS`] threads;
/// returns the child's wait status. Of what's in `scripts`' folders it lets
/// go on only scripts. A stop reaches the child directly,
/// in this process's group.
pub fn supervise(listener: OwnedFd, child: libc::pid_t, watch: Watch, scripts: Scripts) -> i32 {
    // Its descriptors, the listener and `learn`'s pipe, are its own: not
    // dumpable, no program in the sandbox opens them through
    // `/proc/<pid>/fd` or takes them with `pidfd_getfd`. (It still reads
    // the programs' memory: that's theirs to allow, and they're dumpable.)
    // SAFETY: a plain prctl on this process.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    // Its child is in its process group, which every stop reaches
    // whole: the terminal's, and on Linux a stop sent to the sandbox
    // ([`crate::linux::session`]). Each is left to reach the child
    // directly, never passed on a second time; this process outlives it
    // and ends as it did.
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT] {
        // SAFETY: ignoring a signal installs no handler.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
    // Held until this process exits, with the child: the receivers wait
    // on it for good.
    let listener: &'static OwnedFd = Box::leak(Box::new(listener));
    let reports: &'static Reports = Box::leak(Box::new(Reports::new(watch, scripts)));
    let mut receiving = 0;
    for _ in 0..RECEIVERS {
        let spawned = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                loop {
                    answer(listener.as_raw_fd(), reports);
                }
            });
        receiving += usize::from(spawned.is_ok());
    }
    if receiving == 0 {
        return alone(listener.as_raw_fd(), child, reports);
    }
    loop {
        let mut status = 0;
        // SAFETY: waits for our own child; a signal passed on interrupts
        // it, and it waits again.
        let waited = unsafe { libc::waitpid(child, &mut status, 0) };
        if waited == child {
            reports.settled();
            return status;
        }
        if waited < 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            return status;
        }
    }
}

/// [`supervise`] on this one thread, none other started (out of
/// threads): it waits for an exec or the child's end, whichever comes.
fn alone(listener: i32, child: libc::pid_t, reports: &Reports) -> i32 {
    // An alarm only interrupts a wait for a call (below): no restart.
    extern "C" fn wake(_: libc::c_int) {}
    // SAFETY: a zeroed sigaction with a handler that does nothing.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = wake as *const () as libc::sighandler_t;
        libc::sigaction(libc::SIGALRM, &action, std::ptr::null_mut());
    }
    // SAFETY: pidfd_open takes a pid and flags, and returns a descriptor.
    let pidfd = unsafe { libc::syscall(libc::SYS_pidfd_open, child, 0) } as i32;
    loop {
        let mut fds = [
            libc::pollfd {
                fd: listener,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: pidfd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // Without a pidfd (it failed), a tenth of a second at a time.
        let (count, wait) = match pidfd >= 0 {
            true => (2, -1),
            false => (1, 100),
        };
        // SAFETY: `fds` holds `count` pollfds.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), count, wait) };
        if ready > 0 && fds[0].revents & libc::POLLIN != 0 {
            // A call can be gone between the poll and here (its program
            // killed), and the wait would be for the next: a second at
            // most, then back to see whether the child is done.
            // SAFETY: alarms, around a wait for a call.
            unsafe { libc::alarm(1) };
            answer(listener, reports);
            unsafe { libc::alarm(0) };
        }
        let mut status = 0;
        // SAFETY: waits for our own child without blocking.
        if unsafe { libc::waitpid(child, &mut status, libc::WNOHANG) } == child {
            return status;
        }
    }
}

/// Waits for one exec from the listener, sees what it starts, and lets
/// it go on.
#[expect(
    clippy::disallowed_methods,
    reason = "rests after an unexpected error rather than spin"
)]
fn answer(listener: i32, reports: &Reports) {
    // SAFETY: the kernel wants a zeroed struct to fill.
    let mut call: libc::seccomp_notif = unsafe { std::mem::zeroed() };
    // SAFETY: an ioctl filling `call`, waiting for the next.
    if unsafe { libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_RECV, &mut call) } != 0 {
        match std::io::Error::last_os_error().raw_os_error() {
            // Gone before it was read (killed), or interrupted.
            Some(libc::ENOENT | libc::EINTR) => {}
            // Anything else, not in a hurry.
            _ => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
        return;
    }
    // Counted before the call goes on: its program can't end the child
    // before its report is made.
    let _in_flight = reports.taken();
    if i64::from(call.data.nr) == libc::SYS_memfd_create {
        memfd(listener, &call);
        return;
    }
    // The file and its interpreters are found while the call waits. Where
    // folders are open to scripts, it goes on only once every one is known
    // to be one that may run; what can't be found is answered with why, as
    // the kernel would. A caller that hides its memory is let on: its file
    // can't be known. Elsewhere Landlock alone decides, and this only
    // names a refusal, after.
    let scripts = &reports.scripts;
    let chain = starts(&call);
    let error = match &chain {
        _ if scripts.folders.is_empty() => None,
        None => None,
        Some(Err(err)) => Some(err.raw_os_error().unwrap_or(libc::EACCES)),
        Some(Ok(chain)) => chain
            .iter()
            .any(|found| scripts.refuses(found))
            .then_some(libc::EACCES),
    };
    // SAFETY: the id is the call's; the kernel answers whether it's live.
    // One whose process is gone could have had another's files read.
    let live = unsafe { libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_ID_VALID, &call.id) } == 0;
    let mut response = libc::seccomp_notif_resp {
        id: call.id,
        val: 0,
        error: error.map_or(0, |errno| -errno),
        flags: match error {
            Some(_) => 0,
            None => libc::SECCOMP_USER_NOTIF_FLAG_CONTINUE as u32,
        },
    };
    // SAFETY: `response` is the struct this ioctl reads. If it fails, the
    // call is gone.
    unsafe { libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_SEND, &mut response) };
    let Some(Ok(chain)) = chain.filter(|_| live) else {
        return;
    };
    let Some(started) = chain.first().map(|found| &found.started) else {
        return;
    };
    let Ok(mut reports) = reports.said.lock() else {
        return;
    };
    let (watch, said) = &mut *reports;
    match watch {
        Watch::Refusals { programs, written } => {
            let refused = chain
                .iter()
                .find(|found| !allows(programs, &found.started.file) && !scripts.script(found));
            if let Some(Found {
                started: refused, ..
            }) = refused
                && said.len() < MOST_SAID
                && said.insert(refused.file.clone())
            {
                // One write, so the program's own output never splits it.
                link_format::aside(link_format::Note(link_format::Sentence::adopt(&refusal(
                    refused, started, written, programs,
                ))));
            }
        }
        Watch::Learn(out) => {
            let mut lines = String::new();
            for Found { started, .. } in &chain {
                lines.push_str(&format!(
                    "{}\t{}\n",
                    started.given.display(),
                    started.file.display()
                ));
            }
            link_format::Reported::reported(out.write_all(lines.as_bytes()), "write to a stream");
        }
    }
}

/// The longest name a memory file takes, and its end (`MFD_NAME_MAX_LEN`).
const MEMFD_NAME: usize = 250;

/// A `memfd_create` the filter handed over, one that could make a file
/// that runs: made here as asked but never runnable (`MFD_NOEXEC_SEAL`,
/// which also refuses making it runnable later), and put in the calling
/// program as the call's answer, a descriptor as the call gives. An error
/// making it is the call's error: the program's own call never runs.
fn memfd(listener: i32, call: &libc::seccomp_notif) {
    let flags = call.data.args[1] as u32;
    let fail = |errno: i32| {
        let mut resp = libc::seccomp_notif_resp {
            id: call.id,
            val: 0,
            error: -errno,
            flags: 0,
        };
        // SAFETY: `resp` is the struct this ioctl reads. If it fails, the
        // call is gone.
        unsafe { libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_SEND, &mut resp) };
    };
    let name = match memfd_name(call.pid, call.data.args[0]) {
        Ok(name) => name,
        Err(errno) => return fail(errno),
    };
    let made = match sealed(&name, flags) {
        Ok(made) => made,
        Err(errno) => return fail(errno),
    };
    let mut add = libc::seccomp_notif_addfd {
        id: call.id,
        flags: libc::SECCOMP_ADDFD_FLAG_SEND as u32,
        srcfd: made.as_raw_fd() as u32,
        newfd: 0,
        newfd_flags: match flags & libc::MFD_CLOEXEC {
            0 => 0,
            _ => libc::O_CLOEXEC as u32,
        },
    };
    // SAFETY: `add` is the struct this ioctl reads. It answers the call
    // with the descriptor it puts in the program.
    if unsafe { libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_ADDFD, &mut add) } < 0 {
        // Its table of descriptors full, say; or the call is gone.
        fail(
            std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::EIO),
        );
    }
}

/// The name a `memfd_create` call of the program at `pid` gives at `at`,
/// as the kernel would read it: `EFAULT` where its memory has none there
/// (a null or unmapped pointer). A program whose memory can't be read at
/// all (it made itself non-dumpable) gets its file named for what it is.
fn memfd_name(pid: u32, at: u64) -> Result<Vec<u8>, i32> {
    let Ok(memory) = std::fs::File::open(format!("/proc/{pid}/mem")) else {
        return Ok(b"memfd".into());
    };
    read_from(&memory, at, MEMFD_NAME).ok_or(libc::EFAULT)
}

/// A memory file named `name`, made with `flags` but never runnable:
/// `MFD_EXEC` dropped, `MFD_NOEXEC_SEAL` added. Ours closes on exec.
/// Both asked for at once is `EINVAL`, as the kernel answers.
fn sealed(name: &[u8], flags: u32) -> Result<OwnedFd, i32> {
    use crate::linux::seccomp::{MFD_EXEC, MFD_NOEXEC_SEAL};
    use std::os::fd::FromRawFd;
    if flags & MFD_EXEC != 0 && flags & MFD_NOEXEC_SEAL != 0 {
        return Err(libc::EINVAL);
    }
    // Read up to its end, so no NUL inside.
    let name = std::ffi::CString::new(name).map_err(|_| libc::EINVAL)?;
    // `MFD_NOEXEC_SEAL` also lets the program add seals of its own, as if
    // it had asked for `MFD_ALLOW_SEALING`: the kernel makes it so.
    let flags = (flags & !MFD_EXEC) | MFD_NOEXEC_SEAL | libc::MFD_CLOEXEC;
    // SAFETY: a NUL-terminated name and flags; it returns a descriptor.
    let fd = unsafe { libc::syscall(libc::SYS_memfd_create, name.as_ptr(), flags) } as i32;
    if fd < 0 {
        return Err(std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EINVAL));
    }
    // SAFETY: the kernel just gave it, and nothing else owns it.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Whether this kernel makes a memory file that can never be run when
/// asked (`MFD_NOEXEC_SEAL`, Linux 6.3 and newer), as the watch needs.
pub fn sealable() -> bool {
    sealed(b"lnk", 0).is_ok()
}

/// What a refused program is told: which file, and the fix. One in a
/// folder the sandbox writes (`written`) never runs, listed or not, so
/// its fix is a folder where programs are built to run, never
/// `[commands] allow`.
pub fn refusal(
    refused: &Started,
    started: &Started,
    written: &[PathBuf],
    programs: &[PathBuf],
) -> String {
    let whose = match refused == started {
        true => String::new(),
        false => format!(" ({}'s interpreter)", started.given.display()),
    };
    let fix = crate::programs::fix(&refused.file, &refused.given, written, programs);
    format!(
        "lnk sandbox: refused {}{whose}: {fix}",
        refused.given.display()
    )
}

/// The file `call` starts, and its interpreters after it, or the error it
/// would get. None where its caller hides its memory.
fn starts(call: &libc::seccomp_notif) -> Option<std::io::Result<Vec<Found>>> {
    let args = call.data.args;
    let (dirfd, at) = match i64::from(call.data.nr) == libc::SYS_execveat {
        true => (args[0] as i32, args[1]),
        false => (libc::AT_FDCWD, args[0]),
    };
    let path = read_path(call.pid, at)?;
    Some(path.and_then(|path| Caller(call.pid).starts(dirfd, &path)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_memory_file_made_here_never_runs() {
        use crate::linux::seccomp::{MFD_EXEC, MFD_NOEXEC_SEAL};
        if !sealable() {
            link_test_kit::gate::lacks(
                "sealed memory files",
                "this kernel can't seal a memory file",
                None,
            );
            return;
        }
        assert_eq!(
            sealed(b"x", MFD_EXEC | MFD_NOEXEC_SEAL).err(),
            Some(libc::EINVAL)
        );
        for flags in [0, MFD_EXEC, libc::MFD_ALLOW_SEALING] {
            let made = sealed(b"x", flags).unwrap();
            let meta = std::fs::File::from(made.try_clone().unwrap())
                .metadata()
                .unwrap();
            assert_eq!(
                std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111,
                0
            );
            // SAFETY: fchmod on our own descriptor.
            assert_ne!(unsafe { libc::fchmod(made.as_raw_fd(), 0o755) }, 0);
        }
    }

    #[test]
    fn a_memory_files_name_is_read_as_the_kernel_would() {
        let me = std::process::id();
        let name = c"lnk-name";
        let at = name.as_ptr() as u64;
        assert_eq!(memfd_name(me, at).unwrap(), b"lnk-name");
        // A null pointer: EFAULT, as the kernel answers.
        assert_eq!(memfd_name(me, 0), Err(libc::EFAULT));
        // Longer than a name can be: cut, for the kernel to refuse.
        let long = std::ffi::CString::new(vec![b'a'; 400]).unwrap();
        let read = memfd_name(me, long.as_ptr() as u64).unwrap();
        assert_eq!(read.len(), MEMFD_NAME);
        assert_eq!(sealed(&read, 0).err(), Some(libc::EINVAL));
    }

    #[test]
    fn learning_offers_what_isnt_listed_by_name_and_marks_interpreters() {
        let path = std::ffi::OsString::from("/usr/bin:/bin");
        let find = |name: &str| crate::resolve(&link_files::find_program(name, &path).unwrap());
        let (sh, env, ls) = (find("sh"), find("env"), find("ls"));
        let line = |given: &str, file: &Path| format!("{given}\t{}\n", file.display());
        let lines = [
            line("/usr/bin/sh", &sh),
            line("/usr/bin/sh", &sh),
            line("/usr/bin/env", &env),
            line("/usr/bin/ls", &ls),
            line("/opt/lnk/lnk-sandbox", Path::new("/opt/lnk/lnk-sandbox")),
            line("/work/out/tool", Path::new("/work/out/tool")),
            line("/tmp/x", Path::new("/tmp/x")),
            line(
                "/usr/lib/git-core/git-remote-https",
                Path::new("/usr/lib/git-core/git-remote-https"),
            ),
        ]
        .concat();
        let listed = [ls.clone()];
        let learned = learned(
            &lines,
            Some(&listed),
            &["/opt/lnk/lnk-sandbox".into()],
            &["/work/out".into()],
            &path,
        );
        assert_eq!(
            learned.add,
            [
                ("sh".to_string(), true),
                ("env".to_string(), false),
                ("/usr/lib/git-core/git-remote-https".to_string(), false),
            ]
        );
        assert_eq!(
            learned.writable,
            [PathBuf::from("/work/out/tool"), "/tmp/x".into()]
        );
        assert_eq!(learned.ran, 7);
        // "*": nothing to add.
        assert!(learned_any(&lines, &path).add.is_empty());
        assert!(interpreter(Path::new("/usr/bin/python3.12")));
        assert!(!interpreter(Path::new("/usr/bin/git")));
        for more in [
            "/bin/ash",
            "/usr/bin/php-cgi8.3",
            "/usr/bin/R",
            "/usr/bin/qjs",
        ] {
            assert!(interpreter(Path::new(more)), "{more}");
        }
    }

    fn learned_any(lines: &str, path: &std::ffi::OsStr) -> Learned {
        learned(lines, None, &[], &[], path)
    }

    #[test]
    fn a_link_to_a_listed_program_is_that_program() {
        let dir = std::env::temp_dir().join(format!("lnk-execs-link-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let listed = dir.join("bin/tool");
        std::fs::write(&listed, "").unwrap();
        let hard = dir.join("hard");
        std::fs::hard_link(&listed, &hard).unwrap();
        let other = dir.join("other");
        std::fs::write(&other, "").unwrap();
        let programs = [listed.clone()];
        assert!(allows(&programs, &listed));
        assert!(allows(&programs, &hard));
        assert!(!allows(&programs, &other));
        assert!(allows(&[dir.join("bin")], &listed));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The sandbox ends only once every exec taken has been reported:
    /// one still being looked at when the child exits holds it until its
    /// report is made.
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn the_end_waits_for_every_exec_taken_to_be_reported() {
        let watch = Watch::Refusals {
            programs: Vec::new(),
            written: Vec::new(),
        };
        let reports = Reports::new(watch, Scripts::default());
        let reported = std::sync::atomic::AtomicBool::new(false);
        let (taken, take) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _in_flight = reports.taken();
                taken.send(()).unwrap();
                // Its program has gone on, failed, and the child exited,
                // while its report is still being made.
                std::thread::sleep(std::time::Duration::from_millis(300));
                reported.store(true, std::sync::atomic::Ordering::SeqCst);
            });
            take.recv().unwrap();
            reports.settled();
            assert!(
                reported.load(std::sync::atomic::Ordering::SeqCst),
                "the sandbox ended before its report"
            );
        });
    }

    #[test]
    fn a_refusal_names_the_file_and_the_fix() {
        let started = Started {
            given: "/work/run.sh".into(),
            file: "/work/run.sh".into(),
        };
        let node = Started {
            given: "/usr/bin/node".into(),
            file: "/usr/lib/node/node".into(),
        };
        assert_eq!(
            refusal(&started, &started, &[], &[]),
            "lnk sandbox: refused /work/run.sh: add it to [commands] allow"
        );
        assert_eq!(
            refusal(&node, &started, &[], &[]),
            "lnk sandbox: refused /usr/bin/node (/work/run.sh's interpreter): grant its \
             toolchain, node (--commands.toolchains node), or add it to [commands] allow"
        );
    }

    /// A program in a folder the sandbox writes runs only by the toolchain
    /// that compiles it: its refusal says so and names those that do, never
    /// `[commands] allow`.
    #[test]
    fn a_refusal_in_a_written_folder_names_the_toolchains_that_compile() {
        let prime = Started {
            given: "/home/a/work/./prime".into(),
            file: "/home/a/work/prime".into(),
        };
        let said = refusal(&prime, &prime, &["/home/a/work".into()], &[]);
        assert!(
            said.starts_with("lnk sandbox: refused /home/a/work/./prime: "),
            "{said}"
        );
        assert!(said.contains("a folder the sandbox writes"), "{said}");
        let grant = said.split_once("--commands.toolchains ").unwrap().1;
        for (toolchain, declared) in link_sandbox_contract::toolchains::all() {
            let named = grant.split_once(')').unwrap().0;
            let named = named
                .split([',', ' '])
                .any(|name| name == format!("{toolchain:?}").to_lowercase());
            assert_eq!(named, declared.runs_written, "{toolchain:?}: {said}");
        }
        assert!(!said.contains("[commands] allow"), "{said}");
    }
}
