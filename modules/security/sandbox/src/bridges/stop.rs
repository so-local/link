//! Ending a tool's server whole. Its input is closed first, by its owner,
//! and it gets the sandbox's `tool_stop` to end on its own and close what
//! it started, such as a browser. Then its process group is asked to stop
//! (SIGTERM), given that long again if it's still running, and killed
//! (SIGKILL), so nothing it started outlives it, on a Mac too, where no
//! child learns that its parent ended.
//!
//! On Linux what it started in a session of its own ends with it too: the
//! server adopts what its programs leave, so all of it is known while the
//! server runs ([`whole`]), and what one that ended by itself left is
//! adopted by the bridge or hub that started it, which ends it with the
//! next ([`left_by_ended`]). A sandbox's proxy adopts neither, whichever
//! sandbox's call started the bridge, so one agent's end never ends what
//! another's tool started.

use std::os::unix::process::CommandExt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use link_format::Reported;

/// Has `command`, a server, adopt what its programs leave running, so
/// everything it started is its descendant as long as it runs (Linux).
pub fn whole(command: &mut std::process::Command) {
    // SAFETY: prctl is async-signal-safe and touches only the child.
    unsafe {
        command.pre_exec(link_secretive::process::adopt_children);
    }
}

/// The servers being ended aside ([`aside`]).
static ENDING: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());

/// Runs `end`, which ends a server, apart from its session's caller.
pub fn aside(end: impl FnOnce() + Send + 'static) {
    let mut ending = ENDING.lock().unwrap_or_else(|e| e.into_inner());
    ending.retain(|thread| !thread.is_finished());
    ending.push(std::thread::spawn(end));
}

/// Waits for each server being ended [`aside`], and ends what others left:
/// for a process about to end, whose own end would leave them half ended.
pub fn finish() {
    let ending = std::mem::take(&mut *ENDING.lock().unwrap_or_else(|e| e.into_inner()));
    for thread in ending {
        if thread.join().is_err() {
            link_format::daemon::warn!("ending a tool's server panicked");
        }
    }
    left_by_ended();
}

/// Ends `pid`, a server leading a process group of its own, whose input
/// its owner has closed, as the module's page says; the caller reaps it
/// after. Until then its group's ID stays its own, so the signals reach
/// only what it started.
pub fn server(pid: u32, grace: Duration) {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return;
    };
    if pid <= 1 {
        return;
    }
    // Before it's asked: once it ends, what it started has another parent.
    let started = link_service::Tree::of(pid as u32);
    let ended = ended_within(pid, grace);
    // SAFETY: the group made for this server alone, never 0 or -1.
    unsafe { libc::kill(-pid, libc::SIGTERM) };
    if !ended {
        ended_within(pid, grace);
    }
    // SAFETY: as above.
    unsafe { libc::kill(-pid, libc::SIGKILL) };
    match started {
        Ok(Some(mut started)) => started
            .end("a tool's server", grace)
            .reported("end what a tool's server started"),
        Ok(None) => {}
        Err(why) => {
            link_format::daemon::warn!("couldn't tell what a tool's server started: {why:#}")
        }
    }
    left_by_ended();
}

/// Ends and reaps what this process adopted from a server that had ended:
/// each child of its own in another session that a tool's server started,
/// by its environment, or that has none left to read, having ended. What
/// Link started to outlive a run is left, as is what a person's page opened.
fn left_by_ended() {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    link_service::apart::end_all_left(|pid| {
        // SAFETY: plain getters, -1 for a process that's gone.
        let elsewhere = unsafe { libc::getsid(pid as i32) != libc::getsid(0) };
        Ok(!elsewhere || !of_a_tool(pid)?)
    })
    .reported("end what a tool's server left running");
}

/// Whether process `pid` was started with a tool's environment
/// ([`super::tools::TOOL`]), or has none left to read, having ended.
fn of_a_tool(pid: u32) -> std::io::Result<bool> {
    let environment = match std::fs::read(format!("/proc/{pid}/environ")) {
        Ok(environment) => environment,
        // Asked after, as one that has let go of its environment is ending
        // by then. Any other is a program that runs as another user.
        Err(why) => {
            return match link_secretive::process::ending(pid)? {
                true => Ok(true),
                false if why.kind() == std::io::ErrorKind::PermissionDenied => Ok(false),
                false => Err(why),
            };
        }
    };
    Ok(environment.is_empty()
        || environment.split(|&byte| byte == 0).any(|variable| {
            variable
                .strip_prefix(super::tools::TOOL.as_bytes())
                .is_some_and(|rest| rest.starts_with(b"="))
        }))
}

/// Whether `pid` ends within `grace`, left unreaped to be signalled.
fn ended_within(pid: libc::pid_t, grace: Duration) -> bool {
    let start = Instant::now();
    loop {
        if ended(pid) {
            return true;
        }
        if start.elapsed() >= grace {
            return false;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "a server's owner polls for its end, no child's exit to wait on without reaping it"
        )]
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether `pid`, this process's child, has ended, without reaping it.
fn ended(pid: libc::pid_t) -> bool {
    // SAFETY: waitid on a child of this process, writing only into
    // `info`; WNOWAIT leaves it to be reaped by its owner.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let found = libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        );
        // Ended (its pid filled in), or no longer this process's child.
        found != 0 || info.si_pid() != 0
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::CommandExt;
    use std::time::Duration;

    use link_test_kit::wait;

    /// A server that ends when its input closes ends then, on its own,
    /// and what it started that stays is ended with its group.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_server_and_what_it_started_end() {
        let dir = link_test_kit::TempDir::new("stop");
        let stays = dir.join("stays");
        link_test_kit::write_program(&stays, "#!/bin/sh\nwhile :; do sleep 1; done\n").unwrap();
        let script = format!("{} & read line; exit 0", stays.display());
        let mut child = link_test_kit::env::command("sh", &dir)
            .args(["-c", &script])
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        wait::eventually("what it started", Duration::from_secs(10), || {
            match link_test_kit::process::left_under(&dir).is_empty() {
                true => Err("not yet"),
                false => Ok(()),
            }
        });
        drop(child.stdin.take());
        super::server(child.id(), Duration::from_secs(5));
        // Ended on its own: its own exit, never a signal's.
        assert!(
            child.wait().unwrap().success(),
            "its own exit, not a signal"
        );
        wait::eventually("what it started ended", Duration::from_secs(10), || {
            match link_test_kit::process::left_under(&dir).as_slice() {
                [] => Ok(()),
                left => Err(left.join(", ")),
            }
        });
    }

    /// A program that has ended says nothing of what started it, so it's
    /// taken for a tool's and reaped; one that runs is by its environment.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_a_tool_left_is_known_once_ended_too() {
        let dir = link_test_kit::TempDir::new("stop");
        for of_a_tool in [false, true] {
            let mut command = link_test_kit::env::command("sleep", &dir);
            command.arg("60");
            if of_a_tool {
                command.env(crate::bridges::tools::TOOL, "fake");
            }
            let left = link_test_kit::ChildGroup::spawn_session(&mut command).unwrap();
            let pid = left.id();
            assert_eq!(super::of_a_tool(pid).unwrap(), of_a_tool, "as it runs");
            // SAFETY: the group this test started, held unreaped.
            unsafe { libc::kill(-(pid as i32), libc::SIGTERM) };
            wait::eventually("it to end", Duration::from_secs(10), || {
                super::ended(pid as i32).then_some(())
            });
            assert!(super::of_a_tool(pid).unwrap(), "once it ended");
        }
    }

    /// A server that stays when its input closes and ignores SIGTERM is
    /// killed.
    #[test]
    fn a_server_that_stays_is_ended() {
        let dir = link_test_kit::TempDir::new("stop");
        let mut child = link_test_kit::env::command("sh", &dir)
            .args(["-c", "trap '' TERM; while :; do sleep 1; done"])
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdin.take());
        super::server(child.id(), Duration::from_millis(100));
        let status = wait::exited("the server", &mut child, Duration::from_secs(10));
        assert!(!status.success());
    }
}
