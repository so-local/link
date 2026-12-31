//! What `lnk env here` starts: the specs it writes, the processes it
//! tracks and stops, and the pipes it hands them.

use super::*;

/// Where the sandbox specs a request holds as text are written while
/// they're used: in Link's settings, which no sandbox writes.
pub(super) fn runs_dir() -> PathBuf {
    link_files::layout::Hidden::Envs.path().join("runs")
}

/// `text`, a sandbox spec, written to a file of its own in [`runs_dir`],
/// `<label>-<random>.toml`, as [`write_new`] writes. Its
/// paths are `~/` or absolute ([`super::check_shipped`]), so none is
/// read from where it's written.
pub(super) fn write_spec(label: &str, text: &str) -> anyhow::Result<PathBuf> {
    write_spec_in(&runs_dir(), label, text)
}

/// [`write_spec`], in `dir`.
fn write_spec_in(dir: &Path, label: &str, text: &str) -> anyhow::Result<PathBuf> {
    link_files::create_private_dir(dir)?;
    let path = dir.join(format!("{label}-{}.toml", crate::remote::random_hex(8)?));
    write_new(&path, text)?;
    Ok(path)
}

/// `text` written to `path`, made new (never one that's there), 600.
pub(super) fn write_new(path: &Path, text: &str) -> anyhow::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .within(format!("writing {}", path.display()))?;
    file.write_all(text.as_bytes())
        .within(format!("writing {}", path.display()))
}

/// The children this started, each its own process group, stopped when
/// its input closes.
static CHILDREN: Mutex<Children> = Mutex::new(Children {
    stopping: false,
    groups: Vec::new(),
});

struct Children {
    /// Whether they're being stopped: nothing starts from then on, so
    /// what a stop missed can't be a child started meanwhile.
    stopping: bool,
    groups: Vec<u32>,
}

fn children() -> std::sync::MutexGuard<'static, Children> {
    CHILDREN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn untrack(child: &Child) {
    children().groups.retain(|pid| *pid != child.id());
}

/// How a signal to a process group went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sent {
    /// It's there, and took it.
    Taken,
    /// No such group.
    Gone,
    /// It's there, and neither this user nor `sudo` could signal it.
    Refused,
}

/// Stops `pid`'s process group: asked, then made to after a moment. One
/// this user may not signal, a root stage's, is signalled through `sudo`,
/// as it was started; one that couldn't be is said.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a stopping group before killing it"
)]
pub(super) fn stop_group(pid: u32) {
    let pause = || std::thread::sleep(Duration::from_millis(100));
    if !stopped(|signal| signal_group(pid, signal), pause) {
        link_format::aside_failed(
            "stop what this started",
            &format!("process group {pid} is another user's and takes no signal"),
        );
    }
}

/// [`stop_group`] of the group `send` signals, false when it's still
/// there: only a group that's gone has stopped, never one that refused.
fn stopped(send: impl Fn(i32) -> Sent, pause: impl Fn()) -> bool {
    send(libc::SIGTERM);
    for _ in 0..30 {
        pause();
        // Signal 0 only asks whether it's there.
        if send(0) == Sent::Gone {
            return true;
        }
    }
    send(libc::SIGKILL) != Sent::Refused
}

/// `signal` sent to `pid`'s process group, through `sudo` when it's
/// another user's.
fn signal_group(pid: u32, signal: i32) -> Sent {
    // SAFETY: kill sends a signal; what's wrong is an error it returns.
    if unsafe { libc::kill(-(pid as i32), signal) } == 0 {
        return Sent::Taken;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => return Sent::Gone,
        // Another user's, so there: nothing more to ask.
        _ if signal == 0 => return Sent::Taken,
        _ => {}
    }
    let sent = link_secretive::process::command(sudo())
        .args(["-n", "--", "kill", "-s", &signal.to_string(), "--"])
        .arg(format!("-{pid}"))
        .stdin(Stdio::null())
        .status();
    match sent {
        Ok(status) if status.success() => Sent::Taken,
        // It may have ended since: asked once more.
        // SAFETY: as above.
        _ if unsafe { libc::kill(-(pid as i32), 0) } != 0
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) =>
        {
            Sent::Gone
        }
        _ => Sent::Refused,
    }
}

/// Stops every child this started, lets none start after, then removes
/// what their stages' inputs were copied to. A second call returns once the
/// first is done, so neither thread ends this with a child half stopped.
pub(super) fn stop_all() {
    static STOP: Mutex<()> = Mutex::new(());
    let _one = STOP.lock().unwrap_or_else(|e| e.into_inner());
    let groups = {
        let mut children = children();
        children.stopping = true;
        std::mem::take(&mut children.groups)
    };
    for pid in groups.into_iter().rev() {
        stop_group(pid);
    }
    copies::remove_all();
}

/// The `lnk` this machine runs, in full, for a background service.
pub(super) fn lnk_path() -> anyhow::Result<String> {
    let exe = link_secretive::process::program()?;
    let lnk = exe.with_file_name(format!("lnk{}", std::env::consts::EXE_SUFFIX));
    Ok(match std::env::var_os(link_core::LNK_EXE) {
        Some(path) => PathBuf::from(path),
        None => lnk,
    }
    .display()
    .to_string())
}

/// `sudo`, or a stand-in for tests (`LNK_SUDO`), which a debug build
/// alone reads: what runs as root is never a program a variable names.
pub fn sudo() -> PathBuf {
    link_secretive::test_var("LNK_SUDO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("sudo"))
}

/// The variables [`kept`] keeps.
const KEPT: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "TERM",
    link_core::release::RELEASES_VAR,
];

/// What a root command keeps of this one's environment: the releases
/// this machine's `lnk` follows (`LNK_RELEASES_URL`, a location, never a
/// secret) among them, so an `lnk` it runs installs from them too.
pub(super) fn kept() -> Vec<(String, String)> {
    KEPT.iter()
        .filter_map(|k| Some((k.to_string(), std::env::var(k).ok()?)))
        .collect()
}

/// `command` started from `cwd`, its own process group, its input
/// closed, tracked to be stopped.
pub(super) fn spawn(mut command: Command, cwd: &Path, capture: bool) -> anyhow::Result<Child> {
    command.current_dir(cwd).stdin(Stdio::null());
    if capture {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    // Under one lock, so a stop sees it or it never starts.
    let mut children = children();
    ensure!(!children.stopping, "this is being stopped");
    let child = command
        .spawn()
        .within(format!("running {:?}", command.get_program()))?;
    children.groups.push(child.id());
    Ok(child)
}

/// A pipe: its read end, its write end.
pub(super) fn pipe() -> anyhow::Result<(std::os::fd::OwnedFd, std::os::fd::OwnedFd)> {
    use std::os::fd::FromRawFd;
    let mut fds = [0; 2];
    // SAFETY: pipe fills two descriptors, owned from here; close-on-exec,
    // so no other child inherits them.
    #[cfg(target_os = "linux")]
    let made = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
    #[cfg(not(target_os = "linux"))]
    let made = unsafe {
        let made = libc::pipe(fds.as_mut_ptr());
        if made == 0 {
            libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(fds[1], libc::F_SETFD, libc::FD_CLOEXEC);
        }
        made
    };
    ensure!(made == 0, "a pipe: {}", std::io::Error::last_os_error());
    // SAFETY: just made, each owned once.
    Ok(unsafe {
        (
            std::os::fd::OwnedFd::from_raw_fd(fds[0]),
            std::os::fd::OwnedFd::from_raw_fd(fds[1]),
        )
    })
}

/// Gives `command`'s program `fd` as its descriptor 3, open across
/// exec; this process's copy is the caller's to drop once it's spawned.
pub(super) fn pass_fd(command: &mut Command, fd: &std::os::fd::OwnedFd) {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let raw = fd.as_raw_fd();
    // SAFETY: dup2 and fcntl are async-signal-safe: descriptor 3 in the
    // child is the pipe's read end, without close-on-exec.
    unsafe {
        command.pre_exec(move || {
            if raw == 3 {
                let flags = libc::fcntl(3, libc::F_GETFD);
                if flags < 0 || libc::fcntl(3, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            } else if libc::dup2(raw, 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    /// A root stage's `lnk` installs from the releases its machine follows.
    #[test]
    fn a_root_command_keeps_the_releases_followed() {
        assert!(super::KEPT.contains(&link_core::release::RELEASES_VAR));
    }

    use super::*;

    /// Only a group that's gone has stopped: one that refuses a signal is
    /// waited on, killed, and said to be there still when that's refused.
    #[test]
    fn a_group_that_refuses_a_signal_isnt_taken_as_gone() {
        let sent = std::cell::RefCell::new(Vec::new());
        let stop = |answer: &dyn Fn(i32) -> Sent| {
            sent.borrow_mut().clear();
            stopped(
                |signal| {
                    sent.borrow_mut().push(signal);
                    answer(signal)
                },
                || {},
            )
        };
        assert!(!stop(&|_| Sent::Refused));
        assert_eq!(sent.borrow().last(), Some(&libc::SIGKILL));
        assert!(stop(&|signal| match signal {
            0 => Sent::Gone,
            _ => Sent::Taken,
        }));
        assert_eq!(*sent.borrow(), [libc::SIGTERM, 0]);
        assert!(stop(&|_| Sent::Taken));
        assert_eq!(sent.borrow().last(), Some(&libc::SIGKILL));
    }

    #[test]
    fn a_spec_shipped_is_written_new_and_only_for_its_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = link_test_kit::TempDir::new("env-runs");
        let first = write_spec_in(&dir, "job-a", "name = \"s\"\n").unwrap();
        let second = write_spec_in(&dir, "job-a", "name = \"s\"\n").unwrap();
        assert_ne!(first, second, "each made new");
        assert_eq!(
            std::fs::metadata(&first).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(first.starts_with(&*dir));
        // Link's settings, which no sandbox writes.
        assert!(runs_dir().starts_with(link_files::installation_dir()));
    }
}
