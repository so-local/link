//! The adapter's `ps` stand-in (`src/workarounds/ps.rs`), run as Codex's
//! bundled server runs it: by the name `ps`, asking one process's state
//! and start time. On Linux it reads `/proc`, which proves its logic
//! here; on a Mac it reads libproc.

#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use link_test_kit::{ChildGroup, Deadline, TempDir};

/// `lnk-openclaw`, linked as `ps` in `dir`.
fn stand_in(dir: &Path) -> PathBuf {
    let ps = dir.join("ps");
    link_test_kit::programs::link_program(Path::new(env!("CARGO_BIN_EXE_lnk-openclaw")), &ps)
        .unwrap();
    ps
}

/// The stand-in run with `args`, in `home`.
fn ps(home: &Path, args: &[&str]) -> Output {
    let mut command = link_test_kit::env::command(stand_in(home), home);
    command.args(args);
    Deadline::new("the ps stand-in", Duration::from_secs(10)).output(&mut command)
}

/// Process `pid`'s `stat` and `lstart`, as the stand-in prints them,
/// each column at macOS ps's width.
fn asked(home: &Path, pid: u32) -> (String, jiff::Timestamp) {
    let out = ps(
        home,
        &["-p", &pid.to_string(), "-o", "stat=", "-o", "lstart="],
    );
    let line = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success(),
        "{line:?} {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(line.len(), 4 + 1 + 28 + 1, "{line:?}");
    let (stat, lstart) = line.split_at(5);
    let started = jiff::fmt::strtime::parse("%a %b %e %H:%M:%S %Y", lstart.trim())
        .and_then(|t| t.to_datetime())
        .and_then(|t| t.to_zoned(jiff::tz::TimeZone::system()))
        .unwrap_or_else(|err| panic!("{lstart:?}: {err}"))
        .timestamp();
    (stat.trim().to_string(), started)
}

/// Its own test's process, and a child it starts: each one's state as it
/// changes, and when each started.
#[test]
fn it_reports_a_process_s_state_and_start() {
    let home = TempDir::new("ps-stand-in");
    let (stat, started) = asked(&home, std::process::id());
    assert!(stat.starts_with(['R', 'S']), "{stat:?}");
    assert!(started <= jiff::Timestamp::now(), "{started}");

    // Linux keeps its boot time in whole seconds, and the start is in
    // whole seconds after it: each truncated, so up to two seconds early.
    let before = jiff::Timestamp::now() - jiff::SignedDuration::from_secs(2);
    let mut sleep = link_test_kit::env::command("sleep", &home);
    sleep.arg("60");
    let child = ChildGroup::spawn(&mut sleep).unwrap();
    let after = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(1);
    let pid = child.id();
    // A group of its own, not a session's leader, and no terminal: its
    // state's letter, and `N` or `<` only if the tests run at another
    // priority.
    let started =
        link_test_kit::wait::eventually("the child asleep", Duration::from_secs(10), || {
            let (stat, started) = asked(&home, pid);
            assert!(!stat.contains(['s', '+']), "{stat:?}");
            stat.starts_with('S').then_some(started)
        });
    assert!(
        before <= started && started <= after,
        "{before} {started} {after}"
    );
    // SAFETY: the child this test started, in its own group.
    assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGSTOP) }, 0);
    link_test_kit::wait::eventually("the child stopped", Duration::from_secs(10), || {
        asked(&home, pid).0.starts_with('T')
    });
    let alone = ps(&home, &["-p", &pid.to_string(), "-o", "stat="]);
    let alone = String::from_utf8(alone.stdout).unwrap();
    assert!(alone.starts_with('T') && alone.len() == 4 + 1, "{alone:?}");
}

/// Any other question is refused, naming what it was asked.
#[test]
fn it_refuses_any_other_question() {
    let home = TempDir::new("ps-refuses");
    let pid = std::process::id().to_string();
    for args in [
        &["aux"][..],
        &["-p", &pid, "-o", "pid="],
        &["-p", &pid, "-o", "stat=", "-A"],
        &[],
    ] {
        let out = ps(&home, args);
        assert!(!out.status.success(), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(
            said.contains("stand-in") && said.contains(&args.join(" ")),
            "{args:?}: {said}"
        );
    }
}
