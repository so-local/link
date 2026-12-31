//! A wrapper in front of its child: the stops sent to it passed on, and
//! what the child leaves running ended with it.
//!
//! A wrapper is its child's subreaper, so what the child leaves running
//! as it ends becomes the wrapper's own child. [`end_left`] ends the
//! program it names (bubblewrap's first process, which ignores every
//! stop from outside its namespace but SIGKILL), never handing it to the
//! machine's init, where nothing would end it. What else is left goes on,
//! unless the wrapper was asked to stop: [`end_all_left`] then ends all
//! but what Link started to outlive it.

/// Which of the terminal's own signals (SIGINT, SIGQUIT) [`stand_in_front`]
/// passes on.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terminal {
    /// The child is in the terminal's group, so they reach it directly:
    /// ignored here, so this process outlives it and sees it end.
    Reaches,
    /// Passed on like the rest: the child isn't in the terminal's group.
    Passed,
}

/// Prepares this process to adopt orphaned descendants on Linux. Call
/// before starting a managed program: it can orphan a child before
/// spawn returns. A refused setup is returned, never left until cleanup.
/// Other systems have no subreaper setting to prepare.
pub fn adopt_children() -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    // SAFETY: changes only the calling process's orphan-adoption setting.
    if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } != 0 {
        return Err(at(
            std::io::Error::last_os_error(),
            "preparing to adopt orphaned descendants",
        ));
    }
    Ok(())
}

/// `child`, which this process stands in front of and waits for: SIGTERM
/// and SIGHUP sent here passed on to it, and the terminal's own as
/// `terminal` says. The one way a wrapper hands its stop on. Once per
/// process: a later call names a new child.
/// Call [`adopt_children`] before starting the child.
#[cfg(unix)]
pub fn stand_in_front(child: u32, terminal: Terminal) {
    stand_in_front_of(child as i32, terminal);
}

/// As [`stand_in_front`], passing stops to the child's whole process
/// group. The child must lead a group made for this run alone.
#[cfg(unix)]
pub fn stand_in_front_group(child: u32, terminal: Terminal) {
    assert!(child > 1 && child <= i32::MAX as u32);
    stand_in_front_of(-(child as i32), terminal);
}

/// The child [`stand_in_front`] passes stops to: a process, or a group
/// as a negative number; 0, none.
#[cfg(unix)]
static CHILD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// A pidfd for the process whose group [`pass_to_group_led_by`] passes
/// stops to; -1, none. Never closed once set: a stop being passed on on
/// another thread may hold its number still, which must never come to
/// name another descriptor.
#[cfg(target_os = "linux")]
static LEADER: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// How many seconds after a SIGTERM what this process stands in front of
/// is killed ([`kill_once_asked`]); 0, never.
#[cfg(unix)]
static KILLED_AFTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Whether a SIGTERM was sent to this process standing in front.
#[cfg(unix)]
static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Kills (SIGKILL) what this process stands in front of `after` the first
/// SIGTERM sent here, whole seconds and at least one, if it hasn't ended
/// by then: whoever asked this process to stop kills it alone in the end,
/// which would leave its child running on. A SIGHUP or one of the
/// terminal's own signals is passed on alone, since programs take those
/// for more than a stop. Call it before [`stand_in_front`].
#[cfg(unix)]
pub fn kill_once_asked(after: std::time::Duration) {
    let seconds = u32::try_from(after.as_secs()).unwrap_or(u32::MAX).max(1);
    KILLED_AFTER.store(seconds, std::sync::atomic::Ordering::Relaxed);
    // SAFETY: the handler only makes async-signal-safe calls.
    unsafe { libc::signal(libc::SIGALRM, end as *const () as libc::sighandler_t) };
}

/// Whether this process, standing in front of another, was asked to stop
/// (SIGTERM).
#[cfg(unix)]
pub fn asked_to_stop() -> bool {
    ASKED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Kills the child, or its group, that [`stand_in_front`] named.
#[cfg(unix)]
extern "C" fn end(_: libc::c_int) {
    let child = CHILD.load(std::sync::atomic::Ordering::Relaxed);
    if !(-1..=1).contains(&child) {
        // SAFETY: kill is async-signal-safe.
        unsafe { libc::kill(child, libc::SIGKILL) };
    }
}

#[cfg(unix)]
fn stand_in_front_of(child: i32, terminal: Terminal) {
    use std::sync::atomic::Ordering;
    extern "C" fn pass(signal: libc::c_int) {
        if signal == libc::SIGTERM && !ASKED.swap(true, Ordering::Relaxed) {
            let after = KILLED_AFTER.load(Ordering::Relaxed);
            if after > 0 {
                // SAFETY: alarm is async-signal-safe.
                unsafe { libc::alarm(after) };
            }
        }
        #[cfg(target_os = "linux")]
        {
            let leader = LEADER.load(Ordering::Relaxed);
            // SAFETY: a raw system call is async-signal-safe. The pidfd
            // holds its process's number, so the group it names is never
            // another's; with no member left (or a kernel before Linux 6.9,
            // which has no PIDFD_SIGNAL_PROCESS_GROUP) it fails, and the
            // child this process holds unreaped is sent the stop instead.
            if leader >= 0
                && unsafe {
                    libc::syscall(
                        libc::SYS_pidfd_send_signal,
                        leader,
                        signal,
                        std::ptr::null::<libc::siginfo_t>(),
                        libc::PIDFD_SIGNAL_PROCESS_GROUP,
                    )
                } == 0
            {
                return;
            }
        }
        let child = CHILD.load(Ordering::Relaxed);
        if !(-1..=1).contains(&child) {
            // SAFETY: kill is async-signal-safe.
            unsafe { libc::kill(child, signal) };
        }
    }
    #[cfg(target_os = "linux")]
    LEADER.store(-1, Ordering::Relaxed);
    CHILD.store(child, Ordering::Relaxed);
    let theirs = match terminal {
        Terminal::Reaches => libc::SIG_IGN,
        Terminal::Passed => pass as *const () as libc::sighandler_t,
    };
    for (signal, handler) in [
        (libc::SIGTERM, pass as *const () as libc::sighandler_t),
        (libc::SIGHUP, pass as *const () as libc::sighandler_t),
        (libc::SIGINT, theirs),
        (libc::SIGQUIT, theirs),
    ] {
        // SAFETY: `pass` only makes async-signal-safe calls; SIG_IGN ignores.
        unsafe { libc::signal(signal, handler) };
    }
}

/// The stops [`stand_in_front`] passes on (each it passes, as its
/// `terminal` said) go to the process group `leader` leads, a pidfd, for
/// a child that starts the processes it runs in a session of their own
/// and passes on no stop itself (bubblewrap, a sandbox's first process
/// leading its session): to the child it stands in front of while that
/// group has no member, before its leader makes it or after it ends, or
/// on a kernel before Linux 6.9. The pidfd holds `leader`'s number,
/// so no other process's group is sent a stop. Until the next
/// [`stand_in_front`] or [`stand_aside`]; `leader` is kept open until
/// the process ends.
#[cfg(target_os = "linux")]
pub fn pass_to_group_led_by(leader: std::os::fd::OwnedFd) {
    use std::os::fd::IntoRawFd;
    LEADER.store(leader.into_raw_fd(), std::sync::atomic::Ordering::Relaxed);
}

/// Stops passing stops on, before the child [`stand_in_front`] named is
/// reaped: its number is free from then, and may name another process.
#[cfg(unix)]
pub fn stand_aside() {
    use std::sync::atomic::Ordering;
    #[cfg(target_os = "linux")]
    LEADER.store(-1, Ordering::Relaxed);
    CHILD.store(0, Ordering::Relaxed);
}

/// Runs `command`, a step a person may skip with Ctrl-C: until it has
/// ended, the terminal's own SIGINT and SIGQUIT end the child and what it
/// runs, not this process, and each then does what it did before. They're
/// ignored here before the child starts, so none comes between, and the
/// child is given what this process had of them (ignored stays ignored).
#[cfg(unix)]
pub fn run_past_interrupt(
    command: &mut std::process::Command,
) -> std::io::Result<std::process::ExitStatus> {
    use std::os::unix::process::CommandExt;
    const SIGNALS: [libc::c_int; 2] = [libc::SIGINT, libc::SIGQUIT];
    let before = SIGNALS.map(|signal| {
        // SAFETY: sigaction is a C record with a valid all-zero
        // representation; ignoring a signal runs no code of ours.
        unsafe {
            let mut ignored: libc::sigaction = std::mem::zeroed();
            ignored.sa_sigaction = libc::SIG_IGN;
            let mut old: libc::sigaction = std::mem::zeroed();
            let set = libc::sigaction(signal, &ignored, &mut old);
            (set == 0).then_some((signal, old))
        }
    });
    let theirs = before.map(|kept| {
        kept.map(|(signal, old)| {
            let handler = match old.sa_sigaction {
                libc::SIG_IGN => libc::SIG_IGN,
                _ => libc::SIG_DFL,
            };
            (signal, handler)
        })
    });
    // SAFETY: signal is async-signal-safe, and only these are set.
    unsafe {
        command.pre_exec(move || {
            for (signal, handler) in theirs.into_iter().flatten() {
                libc::signal(signal, handler);
            }
            Ok(())
        })
    };
    let ended = command.status();
    for (signal, old) in before.into_iter().flatten() {
        // SAFETY: puts back what sigaction itself read above.
        unsafe { libc::sigaction(signal, &old, std::ptr::null_mut()) };
    }
    ended
}

/// Waits for `child`, which this process stands in front of, and its
/// exit status: once it has ended, unreaped, this stands aside
/// ([`stand_aside`]), and only then reaps it, so no stop is passed to
/// a number it no longer holds.
#[cfg(unix)]
pub fn wait_in_front(child: &mut std::process::Child) -> std::io::Result<std::process::ExitStatus> {
    // SAFETY: siginfo_t is a C record with a valid all-zero representation.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: the writable record observes this direct child's end
        // without reaping it.
        let waited = unsafe {
            libc::waitid(
                libc::P_PID,
                child.id() as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if waited == 0 {
            break;
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            stand_aside();
            return Err(error);
        }
    }
    stand_aside();
    child.wait()
}

/// Ends (SIGKILL) and reaps each child of this process that runs
/// `program` (its name as the system gives it, `/proc/<pid>/comm`), once
/// the one it stood in front of has been reaped: what that child left
/// running, handed to this process as its subreaper ([`adopt_children`]).
/// A sandbox's first process killed so ends its whole namespace. Call it
/// once the child is reaped.
pub fn end_left(program: &str) -> std::io::Result<()> {
    end_children(Some(program), |_| Ok(false))
}

/// As [`end_left`], every child of this process but those `apart` says
/// outlive it, whatever it runs, and what each leaves in turn: once this
/// process was asked to stop, nothing of its child's runs on, even in a
/// session of its own. Linux alone, where this process adopts them.
pub fn end_all_left(apart: impl Fn(u32) -> std::io::Result<bool>) -> std::io::Result<()> {
    end_children(None, apart)
}

/// Ends and reaps each child of this process that runs `program`, or all,
/// but those that are `apart`.
fn end_children(
    program: Option<&str>,
    apart: impl Fn(u32) -> std::io::Result<bool>,
) -> std::io::Result<()> {
    #[cfg(not(target_os = "linux"))]
    {
        let (_program, _apart) = (program, apart);
        Ok(())
    }
    #[cfg(target_os = "linux")]
    loop {
        let mut left = Vec::new();
        for pid in children()? {
            let path = procfs().join(pid.to_string()).join("comm");
            let name = match read_record(&path) {
                Ok(name) => name,
                // An owned waiter may already have reaped an ended child.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(at(error, format!("reading {}", path.display()))),
            };
            if program.is_none_or(|program| name.trim_end() == program)
                && process_at(procfs(), pid)?
                    .is_some_and(|status| status.parent == std::process::id() as libc::pid_t)
                && !apart(pid as u32)?
            {
                left.push(pid);
            }
        }
        if left.is_empty() {
            return Ok(());
        }
        for &pid in &left {
            // SAFETY: only this process's own unreaped child, checked above.
            if unsafe { libc::kill(pid, libc::SIGKILL) } < 0 {
                let error = std::io::Error::last_os_error();
                // A child already ended needs no signal.
                if error.raw_os_error() != Some(libc::ESRCH) {
                    return Err(at(error, format!("ending adopted process {pid}")));
                }
            }
        }
        for &pid in &left {
            loop {
                // SAFETY: waits only for the owned child signalled above.
                if unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } >= 0 {
                    break;
                }
                let error = std::io::Error::last_os_error();
                match error.raw_os_error() {
                    Some(libc::EINTR) => continue,
                    // Another owned waiter already reaped it.
                    Some(libc::ECHILD) => break,
                    _ => return Err(at(error, format!("reaping adopted process {pid}"))),
                }
            }
        }
    }
}

/// Whether process `pid` has ended, reaped or not, or is ending: of its
/// memory, its environment and command among it, nothing is left to read,
/// and the system says so in a different way to each user and by each
/// kernel. Linux alone, where a process adopts others.
pub fn ending(pid: u32) -> std::io::Result<bool> {
    #[cfg(not(target_os = "linux"))]
    {
        let _pid = pid;
        Ok(false)
    }
    #[cfg(target_os = "linux")]
    {
        let pid = libc::pid_t::try_from(pid).map_err(std::io::Error::other)?;
        Ok(process_at(procfs(), pid)?.is_none_or(|status| status.ending))
    }
}

/// This process's children, including adopted descendants. Some Linux
/// procfs implementations omit task children files; there, parent IDs in
/// numeric process records give the same set. A mismatched PID view or a
/// real read failure is an error, never an empty set.
#[cfg(target_os = "linux")]
pub(super) fn children() -> std::io::Result<Vec<libc::pid_t>> {
    // SAFETY: only this process's parent identity is read.
    let parent = unsafe { libc::getppid() };
    children_at(procfs(), std::process::id() as libc::pid_t, parent)
}

#[cfg(target_os = "linux")]
fn procfs() -> &'static std::path::Path {
    std::path::Path::new("/proc")
}

#[cfg(target_os = "linux")]
fn children_at(
    proc: &std::path::Path,
    me: libc::pid_t,
    parent: libc::pid_t,
) -> std::io::Result<Vec<libc::pid_t>> {
    let path = proc.join("self/stat");
    let own = read_stat(&path)?;
    if own.pid != me || own.parent != parent {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{} has process/parent {}/{}, expected {me}/{parent}",
                path.display(),
                own.pid,
                own.parent
            ),
        ));
    }
    let tasks = proc.join("self/task");
    let mut missing = false;
    let mut listed = false;
    let mut found = std::collections::BTreeSet::new();
    match std::fs::read_dir(&tasks) {
        Ok(tasks) => {
            for task in tasks {
                let task = task.map_err(|error| at(error, "reading this process's tasks"))?;
                let path = task.path().join("children");
                match read_record(&path) {
                    Ok(text) => {
                        listed = true;
                        for word in text.split_ascii_whitespace() {
                            let pid = number(word).ok_or_else(|| invalid(&path))?;
                            if pid > 1 && pid != me {
                                found.insert(pid);
                            }
                        }
                    }
                    // The kernel may omit this file, or its thread just ended.
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing = true,
                    Err(error) => return Err(at(error, format!("reading {}", path.display()))),
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing = true,
        Err(error) => return Err(at(error, format!("reading {}", tasks.display()))),
    }
    if !missing && listed {
        return Ok(found.into_iter().collect());
    }
    // Rebuild the entire set when any task list was missing: every ID
    // must still name a current direct child in this exact procfs view.
    found.clear();
    for entry in
        std::fs::read_dir(proc).map_err(|error| at(error, format!("reading {}", proc.display())))?
    {
        let entry = entry.map_err(|error| at(error, "reading a process entry"))?;
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(number)
            .filter(|&pid| pid > 1 && pid != me)
        else {
            continue;
        };
        if process_at(proc, pid)?.is_some_and(|status| status.parent == me) {
            found.insert(pid);
        }
    }
    Ok(found.into_iter().collect())
}

#[cfg(target_os = "linux")]
struct Status {
    pid: libc::pid_t,
    parent: libc::pid_t,
    state: char,
    /// Set just ahead of its memory being let go of, until it's reaped.
    ending: bool,
}

/// The kernel's flag of a process that's ending (`PF_EXITING`).
#[cfg(target_os = "linux")]
const EXITING: u64 = 0x4;

#[cfg(target_os = "linux")]
fn number(text: &str) -> Option<libc::pid_t> {
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

#[cfg(target_os = "linux")]
fn invalid(path: &std::path::Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("{} is not a process record", path.display()),
    )
}

/// A process's record at `path`. One whose process ends between its
/// opening and its reading is as missing as one that ended before.
#[cfg(target_os = "linux")]
fn read_record(path: &std::path::Path) -> std::io::Result<String> {
    std::fs::File::open(path).and_then(read_opened)
}

#[cfg(target_os = "linux")]
fn read_opened(record: std::fs::File) -> std::io::Result<String> {
    std::io::read_to_string(record).map_err(|error| match error.raw_os_error() {
        Some(libc::ESRCH) => std::io::Error::new(std::io::ErrorKind::NotFound, error),
        _ => error,
    })
}

#[cfg(target_os = "linux")]
fn read_stat(path: &std::path::Path) -> std::io::Result<Status> {
    let text =
        read_record(path).map_err(|error| at(error, format!("reading {}", path.display())))?;
    let (pid, rest) = text.split_once(" (").ok_or_else(|| invalid(path))?;
    let pid = number(pid)
        .filter(|&pid| pid > 0)
        .ok_or_else(|| invalid(path))?;
    let (_, fields) = rest.rsplit_once(')').ok_or_else(|| invalid(path))?;
    let mut fields = fields.split_ascii_whitespace();
    let state = fields
        .next()
        .filter(|state| state.len() == 1)
        .and_then(|state| state.chars().next())
        .ok_or_else(|| invalid(path))?;
    let parent = fields
        .next()
        .and_then(number)
        .ok_or_else(|| invalid(path))?;
    // Past its group, session, terminal and terminal's group: its flags.
    let exiting = match fields.nth(4).map(str::parse::<u64>) {
        Some(Ok(flags)) => flags & EXITING != 0,
        Some(Err(_)) => return Err(invalid(path)),
        None => false,
    };
    Ok(Status {
        pid,
        parent,
        state,
        ending: exiting || matches!(state, 'Z' | 'X'),
    })
}

#[cfg(target_os = "linux")]
fn process_at(proc: &std::path::Path, pid: libc::pid_t) -> std::io::Result<Option<Status>> {
    let path = proc.join(pid.to_string()).join("stat");
    match read_stat(&path) {
        Ok(status) if status.pid == pid => Ok(Some(status)),
        Ok(_) => Err(invalid(&path)),
        // Processes can disappear between listing the directory and reading it.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "linux")]
pub(super) fn zombie(pid: libc::pid_t) -> std::io::Result<bool> {
    Ok(process_at(procfs(), pid)?.is_some_and(|status| status.state == 'Z'))
}

#[cfg(target_os = "linux")]
pub(super) fn at(error: std::io::Error, what: impl Into<String>) -> std::io::Error {
    #[derive(Debug)]
    struct During {
        what: String,
        error: std::io::Error,
    }
    impl std::fmt::Display for During {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{}: {}", self.what, self.error)
        }
    }
    impl std::error::Error for During {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.error)
        }
    }
    std::io::Error::new(
        error.kind(),
        During {
            what: what.into(),
            error,
        },
    )
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn fixture() -> link_test_kit::TempDir {
        let proc = link_test_kit::TempDir::new("proc-children");
        std::fs::create_dir_all(proc.join("self/task/100")).unwrap();
        std::fs::write(proc.join("self/stat"), "100 (wrapper) S 10 100 100\n").unwrap();
        proc
    }

    /// A process that ends as its record is read is gone, not a failure.
    #[test]
    fn a_record_opened_before_its_process_ends_reads_as_missing() {
        let home = link_test_kit::TempDir::new("proc-ended");
        let mut child = link_test_kit::env::command("sleep", &home)
            .arg("60")
            .spawn()
            .unwrap();
        let records = ["comm", "stat"]
            .map(|name| std::fs::File::open(format!("/proc/{}/{name}", child.id())).unwrap());
        child.kill().unwrap();
        child.wait().unwrap();
        for record in records {
            let error = read_opened(record).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
        }
    }

    #[test]
    fn missing_task_children_still_find_only_our_children() {
        let proc = fixture();
        for (pid, parent) in [(200, 100), (201, 99), (202, 200)] {
            std::fs::create_dir(proc.join(pid.to_string())).unwrap();
            std::fs::write(
                proc.join(format!("{pid}/stat")),
                format!("{pid} (bwrap) S {parent} {pid} {pid}\n"),
            )
            .unwrap();
        }
        assert_eq!(children_at(&proc, 100, 10).unwrap(), [200]);
    }

    #[test]
    fn task_children_keep_the_fast_path_without_a_global_scan() {
        let proc = fixture();
        std::fs::write(proc.join("self/task/100/children"), "200 100 200\n").unwrap();
        // A malformed unrelated record proves the global scan is unused.
        std::fs::create_dir(proc.join("300")).unwrap();
        std::fs::write(proc.join("300/stat"), "not a record").unwrap();
        assert_eq!(children_at(&proc, 100, 10).unwrap(), [200]);
    }

    #[test]
    fn a_different_pid_view_or_invalid_record_is_refused() {
        let proc = fixture();
        assert_eq!(
            children_at(&proc, 99, 10).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(
            children_at(&proc, 100, 9).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        std::fs::create_dir(proc.join("200")).unwrap();
        std::fs::write(proc.join("200/stat"), "201 (bwrap) S 100\n").unwrap();
        assert_eq!(
            children_at(&proc, 100, 10).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_disappeared_process_is_ignored_but_a_real_read_error_is_returned() {
        let proc = fixture();
        std::fs::create_dir(proc.join("200")).unwrap();
        assert!(children_at(&proc, 100, 10).unwrap().is_empty());
        std::fs::create_dir(proc.join("200/stat")).unwrap();
        assert_eq!(
            children_at(&proc, 100, 10).unwrap_err().kind(),
            std::io::ErrorKind::IsADirectory
        );
    }

    /// One is ending from the kernel's word that it is, before it's a
    /// zombie, until it's gone.
    #[test]
    fn a_process_is_ending_from_before_its_memory_is_let_go() {
        let proc = fixture();
        std::fs::create_dir(proc.join("200")).unwrap();
        for (record, ending) in [
            ("S 100 200 200 0 -1 4194304 0", false),
            ("R 100 200 200 0 -1 4194308 0", true),
            ("Z 100 200 200 0 -1 4228108 0", true),
        ] {
            std::fs::write(proc.join("200/stat"), format!("200 (a) {record}\n")).unwrap();
            let status = process_at(&proc, 200).unwrap().unwrap();
            assert_eq!(status.ending, ending, "{record}");
        }
        assert!(!super::ending(std::process::id()).unwrap());
    }

    #[test]
    fn a_comm_with_parentheses_does_not_change_the_parent_field() {
        let proc = fixture();
        std::fs::create_dir(proc.join("200")).unwrap();
        std::fs::write(proc.join("200/stat"), "200 (a (name) here) Z 100 200\n").unwrap();
        assert_eq!(children_at(&proc, 100, 10).unwrap(), [200]);
    }
}
