//! What still runs a module's program as `lnk module remove` removes
//! it, such as the browser tool's server an agent's sandbox started.

/// How long a removal waits for what still runs a module's program to
/// end once told to, before it ends it outright.
const RUNNING_END: std::time::Duration = std::time::Duration::from_secs(5);

/// Ends every process of this user still running `program`, as a
/// sandbox's tool server runs a tool's: told to stop (SIGTERM), then,
/// past [`RUNNING_END`], ended outright. Read from `/proc` on Linux and
/// from the kernel's process list on a Mac. A link to a program elsewhere
/// ends nothing: removing it leaves that program, and whatever runs it,
/// as it is.
#[expect(
    clippy::disallowed_methods,
    reason = "polls processes other programs run until they end"
)]
pub(crate) fn end(program: &std::path::Path) {
    if std::fs::symlink_metadata(program).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let Ok(program) = program.canonicalize() else {
        return;
    };
    let signal = |signal: &str, pids: &[String]| {
        if !pids.is_empty() {
            link_format::answered(
                &format!("end {}", pids.join(" ")),
                link_secretive::process::command("kill")
                    .arg(signal)
                    .args(pids)
                    .stdin(std::process::Stdio::null())
                    .output(),
            );
        }
    };
    signal("-TERM", &running(&program));
    let deadline = std::time::Instant::now() + RUNNING_END;
    while !running(&program).is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    signal("-KILL", &running(&program));
}

/// The processes of this user running `program`, as `/proc` says, one an
/// upgrade replaced since among them ([`runs`]).
#[cfg(target_os = "linux")]
fn running(program: &std::path::Path) -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let Ok(me) = std::fs::metadata("/proc/self").map(|m| m.uid()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .filter(|entry| {
            owned(&entry.path(), me)
                && (runs(&entry.path().join("exe"), program)
                    || guarded_runs(&entry.path(), program))
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Whether the process at `proc` in `/proc` is user `me`'s. Its folder is
/// root's where it guards itself, so its own status says whose it is.
#[cfg(target_os = "linux")]
fn owned(proc: &std::path::Path, me: u32) -> bool {
    std::fs::read_to_string(proc.join("status")).is_ok_and(|status| {
        status
            .lines()
            .find_map(|line| line.strip_prefix("Uid:"))
            .and_then(|uids| uids.split_whitespace().next()?.parse::<u32>().ok())
            == Some(me)
    })
}

/// Whether the process at `proc` in `/proc`, whose file this user is
/// refused, was started as `program`, by its whole path: Link's own
/// programs guard themselves so (`link_secretive::process::guard`), and
/// are started by it.
#[cfg(target_os = "linux")]
fn guarded_runs(proc: &std::path::Path, program: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let refused = std::fs::read_link(proc.join("exe"))
        .is_err_and(|why| why.kind() == std::io::ErrorKind::PermissionDenied);
    refused
        && std::fs::read(proc.join("cmdline")).is_ok_and(|line| {
            let first = line.split(|byte| *byte == 0).next().unwrap_or_default();
            let named = std::path::Path::new(std::ffi::OsStr::from_bytes(first));
            named.is_absolute()
                && (named == program || named.canonicalize().is_ok_and(|at| at == program))
        })
}

/// Whether `exe`, a process's link in `/proc`, runs `program`, or what was
/// there until another took its place, which Linux names by its path and
/// ` (deleted)`. A program that's itself called that is another's.
#[cfg(target_os = "linux")]
fn runs(exe: &std::path::Path, program: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(named) = std::fs::read_link(exe) else {
        return false;
    };
    let mut replaced = program.as_os_str().to_os_string();
    replaced.push(" (deleted)");
    let there = || match (std::fs::metadata(&named), std::fs::metadata(exe)) {
        (Ok(at), Ok(run)) => (at.dev(), at.ino()) == (run.dev(), run.ino()),
        _ => false,
    };
    named == program || (named.as_os_str() == replaced && !there())
}

/// The processes running `program`, as the Mac's kernel lists them
/// (`proc_listallpids`, `proc_pidpath`). Only this user's are its to
/// read, and only theirs a signal reaches. It has no path for a program
/// that was replaced or removed, whose process is told by the path it was
/// started at ([`started_at`]).
#[cfg(target_os = "macos")]
fn running(program: &std::path::Path) -> Vec<String> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: a null buffer asks only how many processes there are.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(count) = usize::try_from(count) else {
        return Vec::new();
    };
    // Room for processes started since it counted.
    let mut pids = vec![0 as libc::pid_t; count + 64];
    let bytes = libc::c_int::try_from(std::mem::size_of_val(pids.as_slice())).unwrap_or(0);
    // SAFETY: the buffer holds `bytes` bytes of pids.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(listed).unwrap_or(0));
    let wanted = program.as_os_str().as_bytes();
    pids.into_iter()
        .filter(|pid| *pid > 0)
        .filter(|pid| {
            let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
            let size = u32::try_from(path.len()).unwrap_or(0);
            // SAFETY: the buffer holds `size` bytes for the path.
            let len = unsafe { libc::proc_pidpath(*pid, path.as_mut_ptr().cast(), size) };
            match usize::try_from(len) {
                Ok(len) if len > 0 => path[..len] == *wanted,
                _ => {
                    std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT)
                        && started_at(*pid).is_some_and(|path| path == wanted)
                }
            }
        })
        .map(|pid| pid.to_string())
        .collect()
}

/// The path process `pid` was started at (`KERN_PROCARGS2`: how many
/// arguments it has, then that path, ended by a zero byte).
#[cfg(target_os = "macos")]
fn started_at(pid: libc::pid_t) -> Option<Vec<u8>> {
    // The most a process's arguments and variables take (`ARG_MAX`).
    let mut args = vec![0u8; 1024 * 1024];
    let mut size = args.len();
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    // SAFETY: the buffer holds `size` bytes, and `name` its three numbers.
    let read = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            3,
            args.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    let path = args.get(size_of::<libc::c_int>()..size)?;
    let path = path.split(|byte| *byte == 0).next()?;
    (read == 0 && !path.is_empty()).then(|| path.to_vec())
}

/// Where no process list is read, nothing is found to end.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn running(_program: &std::path::Path) -> Vec<String> {
    Vec::new()
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use std::path::Path;

    /// `lnk` in a folder of its own, and beside it a module's program,
    /// `lnk-lasting`, a real one so its process runs it, running.
    fn lasting(
        home: &link_test_kit::TempDir,
    ) -> (
        std::path::PathBuf,
        std::path::PathBuf,
        link_test_kit::ChildGroup,
    ) {
        let own = home.join("own");
        std::fs::create_dir_all(&own).unwrap();
        let lnk = own.join("lnk");
        link_test_kit::copy_program(&link_test_kit::programs().join("lnk"), &lnk).unwrap();
        let program = own.join("lnk-lasting");
        link_test_kit::copy_program(Path::new("/bin/sleep"), &program).unwrap();
        let running = started(home, &program);
        (lnk, program, running)
    }

    fn started(home: &Path, program: &Path) -> link_test_kit::ChildGroup {
        let mut running = link_test_kit::env::command(program, home);
        running.arg("300");
        link_test_kit::ChildGroup::spawn(&mut running).unwrap()
    }

    /// `lnk module remove lasting`, which works.
    fn remove(home: &Path, lnk: &Path) {
        let output = link_test_kit::env::command(lnk, home)
            .args(["module", "remove", "lasting"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// An upgrade puts a program in place over the one before, which what
    /// started earlier still runs: a removal ends that too, and never a
    /// program whose own name only looks like a replaced one's.
    #[test]
    fn removing_a_module_ends_what_runs_the_program_an_upgrade_replaced() {
        let home = link_test_kit::TempDir::new("module-remove-replaced");
        let (lnk, program, running) = lasting(&home);
        let new = home.join("own/new");
        link_test_kit::copy_program(Path::new("/bin/sleep"), &new).unwrap();
        std::fs::rename(&new, &program).unwrap();
        let other = home.join("own/lnk-lasting (deleted)");
        link_test_kit::copy_program(Path::new("/bin/sleep"), &other).unwrap();
        let other = started(&home, &other);
        remove(&home, &lnk);
        assert!(!program.exists());
        assert!(
            running.try_status().unwrap().is_some(),
            "the program before it ran on"
        );
        assert!(other.try_status().unwrap().is_none(), "it ended another's");
    }

    /// Link's own programs refuse to be looked into (`process::guard`), so
    /// `/proc` keeps from an ordinary user which file one runs: a removal
    /// tells it by the path it was started at, and ends it all the same.
    #[test]
    #[cfg(target_os = "linux")]
    fn removing_a_module_ends_a_guarded_program_of_an_ordinary_user() {
        use std::os::unix::process::CommandExt;
        const GUARDED: &str = "import ctypes, os, sys, time\n\
            assert ctypes.CDLL(None).prctl(4, 0, 0, 0, 0) == 0\n\
            open(sys.argv[1], 'w').close()\n\
            time.sleep(300)";
        if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import ctypes"]) {
            return;
        }
        let home = link_test_kit::TempDir::short("module-remove-guarded");
        let own = home.join("own");
        std::fs::create_dir_all(&own).unwrap();
        let (lnk, program) = (own.join("lnk"), own.join("lnk-lasting"));
        link_test_kit::copy_program(&link_test_kit::programs().join("lnk"), &lnk).unwrap();
        let python = Path::new("/usr/bin/python3").canonicalize().unwrap();
        link_test_kit::copy_program(&python, &program).unwrap();
        // Root sees every process whole: as root, an ordinary user's.
        let me = std::fs::metadata("/proc/self").unwrap();
        let root = std::os::unix::fs::MetadataExt::uid(&me) == 0;
        let ordinary = |command: &mut std::process::Command| {
            if root {
                command.uid(65534).gid(65534);
            }
        };
        if root {
            let given = link_test_kit::env::command("chown", &home)
                .args(["-R", "65534:65534"])
                .arg(home.path())
                .status();
            assert!(given.unwrap().success());
        }
        let ready = home.join("ready");
        let mut running = link_test_kit::env::command(&program, &home);
        running
            .env("PYTHONHOME", "/usr")
            .args(["-c", GUARDED])
            .arg(&ready);
        ordinary(&mut running);
        let running = link_test_kit::ChildGroup::spawn(&mut running).unwrap();
        link_test_kit::wait::appears(
            "the guarded program",
            &ready,
            std::time::Duration::from_secs(10),
        );
        let mut remove = link_test_kit::env::command(&lnk, &home);
        remove.args(["module", "remove", "lasting"]);
        ordinary(&mut remove);
        let removed = remove.output().unwrap();
        let said = String::from_utf8_lossy(&removed.stderr);
        assert!(removed.status.success(), "{said}");
        assert!(!program.exists());
        assert!(
            running.try_status().unwrap().is_some(),
            "its program ran on once removed: {said}"
        );
    }

    /// A module removed while something still runs its program, as an
    /// agent's sandbox runs `lnk-browser-tool serve`, ends what runs it:
    /// nothing runs a program `lnk module list` no longer has.
    #[test]
    fn removing_a_module_ends_what_still_runs_it() {
        let home = link_test_kit::TempDir::new("module-remove-running");
        let (lnk, program, running) = lasting(&home);
        remove(&home, &lnk);
        assert!(!program.exists());
        assert!(
            running.try_status().unwrap().is_some(),
            "its program ran on once removed"
        );
    }
}
