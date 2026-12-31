//! Nothing inside a sandbox outlives its bubblewrap. Bubblewrap ended
//! before any stop reached its sandbox leaves its first process (the
//! sandbox's process 1), which ignores every stop from outside its
//! namespace but SIGKILL. The stage in front of bubblewrap, its
//! subreaper, ends the first process bubblewrap's report named once
//! bubblewrap has ended.
//!
//! Proved with a stand-in for bubblewrap that does just that: it reports
//! its child on `--info-fd`, as bubblewrap does, and ends, leaving the
//! child running in a session of its own, ignoring SIGTERM.

use std::time::Duration;

use link_test_kit::{ChildGroup, TempDir, wait};

/// Bubblewrap standing in: its first process forked, reported, left.
const LEAVING: &str = r#"#!/usr/bin/python3
import ctypes, os, signal, sys, time
args = sys.argv[1:]
report = int(args[args.index("--info-fd") + 1])
ready, told = os.pipe()
child = os.fork()
if child == 0:
    os.setsid()
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.prctl(15, b"BUBBLEWRAP_NAME", 0, 0, 0) != 0:
        raise OSError(ctypes.get_errno(), "naming bubblewrap's first process")
    assert open("/proc/self/comm").read().strip() == "BUBBLEWRAP_NAME"
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    os.close(report)
    os.close(ready)
    # Holding nothing of the stage's: its output ends when it does.
    null = os.open(os.devnull, os.O_RDWR)
    for fd in (0, 1, 2):
        os.dup2(null, fd)
    os.write(told, b"y")
    os.close(told)
    while True:
        time.sleep(1)
os.close(told)
os.read(ready, 1)
with open(os.path.join(os.path.dirname(sys.argv[0]), "child"), "w") as f:
    f.write(str(child))
os.write(report, ('{"child-pid": %d}\n' % child).encode())
"#;

/// Whether process `pid` runs: one ended, reaped or not, doesn't.
fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| !rest.trim_start().starts_with(['Z', 'X']))
    })
}

/// The stand-in's child, ended if the stage left it: a failing run leaves
/// nothing running.
struct Left(u32);

impl Drop for Left {
    fn drop(&mut self) {
        if alive(self.0) {
            // SAFETY: a signal to the stand-in's own child, still running.
            unsafe { libc::kill(self.0 as libc::pid_t, libc::SIGKILL) };
        }
    }
}

/// A process with the same name outside the cleanup wrapper's family:
/// scanning procfs must never turn its name alone into a cleanup target.
fn unrelated_bwrap(root: &std::path::Path) -> ChildGroup {
    let ready = root.join("unrelated-ready");
    let mut command = link_test_kit::env::command("python3", root);
    command
        .args([
            "-I",
            "-c",
            r#"import ctypes,os,pathlib,sys
libc=ctypes.CDLL(None,use_errno=True)
if libc.prctl(15,sys.argv[1].encode(),0,0,0)!=0:
    raise OSError(ctypes.get_errno(),'naming unrelated process')
assert open('/proc/self/comm').read().strip()==sys.argv[1]
pathlib.Path(sys.argv[2]).write_text('ready')
os.read(0,1)
"#,
        ])
        .arg(link_sandbox_contract::constants::BUBBLEWRAP)
        .arg(&ready)
        .stdin(std::process::Stdio::piped());
    let child = ChildGroup::spawn_session(&mut command).unwrap();
    wait::appears(
        "the unrelated same-name process",
        &ready,
        Duration::from_secs(5),
    );
    child
}

#[test]
fn what_bubblewrap_leaves_running_ends_with_its_stage() {
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    let root = TempDir::new("ends");
    let unrelated = unrelated_bwrap(&root);
    let (home, state) = (root.join("home"), root.join("state"));
    std::fs::create_dir_all(&home).unwrap();
    let bwrap = root.join("bwrap");
    link_test_kit::write_program(
        &bwrap,
        LEAVING.replace(
            "BUBBLEWRAP_NAME",
            link_sandbox_contract::constants::BUBBLEWRAP,
        ),
    )
    .unwrap();
    let output = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &home)
        .arg("placeholders")
        .arg("--dir")
        .arg(&state)
        .arg("--")
        .arg(&bwrap)
        .args(["--new-session", "--", "/bin/true"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let child: u32 = std::fs::read_to_string(root.join("child"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let _left = Left(child);
    wait::eventually(
        "the first process bubblewrap left to end with its stage",
        Duration::from_secs(10),
        || !alive(child),
    );
    assert!(
        unrelated.try_status().unwrap().is_none(),
        "an unrelated same-name process was stopped"
    );
}

/// Bubblewrap standing in, with a first process that ignores a stop, as a
/// sandbox's process 1 does, and has started nothing yet: it reports it
/// and waits for it, as bubblewrap does. Once the stage has read the
/// report (the pipe holds none of it), it says so in `read`, which any
/// user sees: the stage is never dumpable, so its descriptors in `/proc`
/// are root's alone to read.
const SETTING_UP: &str = r#"#!/usr/bin/python3
import ctypes, fcntl, os, signal, struct, sys, termios, time
args = sys.argv[1:]
report = int(args[args.index("--info-fd") + 1])
ready, told = os.pipe()
child = os.fork()
if child == 0:
    os.setsid()
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.prctl(15, b"BUBBLEWRAP_NAME", 0, 0, 0) != 0:
        raise OSError(ctypes.get_errno(), "naming bubblewrap's first process")
    assert open("/proc/self/comm").read().strip() == "BUBBLEWRAP_NAME"
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    os.close(report)
    os.close(ready)
    null = os.open(os.devnull, os.O_RDWR)
    for fd in (0, 1, 2):
        os.dup2(null, fd)
    os.write(told, b"y")
    os.close(told)
    while True:
        time.sleep(1)
os.close(told)
os.read(ready, 1)
with open(os.path.join(os.path.dirname(sys.argv[0]), "child"), "w") as f:
    f.write(str(child))
os.write(report, ('{"child-pid": %d}\n' % child).encode())
waiting = lambda: struct.unpack("i", fcntl.ioctl(report, termios.FIONREAD, b"\0" * 4))[0]
while waiting():
    time.sleep(0.01)
here = os.path.dirname(sys.argv[0])
with open(os.path.join(here, "read.part"), "w") as f:
    f.write("read")
os.rename(os.path.join(here, "read.part"), os.path.join(here, "read"))
os.close(report)
os.waitpid(child, 0)
"#;

/// A stop that comes while the sandbox runs its process 1 alone still
/// ends it: sent to that process's group it would reach no one, as
/// process 1 ignores it, so it goes to bubblewrap, and the stage ends the
/// process 1 bubblewrap leaves.
#[test]
fn a_stop_while_the_sandbox_sets_up_ends_it() {
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    let root = TempDir::new("setting-up");
    let unrelated = unrelated_bwrap(&root);
    let (home, state) = (root.join("home"), root.join("state"));
    std::fs::create_dir_all(&home).unwrap();
    let bwrap = root.join("bwrap");
    link_test_kit::write_program(
        &bwrap,
        SETTING_UP.replace(
            "BUBBLEWRAP_NAME",
            link_sandbox_contract::constants::BUBBLEWRAP,
        ),
    )
    .unwrap();
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), &home);
    command
        .arg("placeholders")
        .arg("--dir")
        .arg(&state)
        .arg("--")
        .arg(&bwrap)
        .args(["--new-session", "--", "/bin/true"]);
    let stage = ChildGroup::spawn(&mut command).unwrap();
    // Once the stage has read bubblewrap's report, which names the first
    // process.
    wait::eventually(
        "the stage to read bubblewrap's report",
        Duration::from_secs(10),
        || root.join("read").exists(),
    );
    let child: u32 = std::fs::read_to_string(root.join("child"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let _left = Left(child);
    stage.terminate();
    wait::eventually("the stopped stage to end", Duration::from_secs(10), || {
        stage.try_status().unwrap()
    });
    wait::eventually(
        "its first process to end with it",
        Duration::from_secs(10),
        || !alive(child),
    );
    assert!(
        unrelated.try_status().unwrap().is_none(),
        "an unrelated same-name process was stopped"
    );
}
