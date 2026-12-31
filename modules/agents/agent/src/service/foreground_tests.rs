//! Stop acknowledges the captured owner only after its final cleanup.
use super::*;
use link_test_kit::{ChildGroup, TempDir, env, wait};
use std::{io::Write, process::Stdio, time::Duration};

/// The owner follows the foreground lock protocol but deliberately
/// holds final cleanup after releasing the lock. An owned wait budget
/// observes refusal there without waiting for the production deadline.
#[test]
fn a_released_lock_does_not_acknowledge_a_live_owner() {
    if !link_test_kit::gate::program(
        "python3",
        &[
            "-c",
            "import fcntl,signal; assert hasattr(signal,'sigwait') and hasattr(signal,'pthread_sigmask')",
        ],
    ) {
        return;
    }
    let home = TempDir::new("foreground-owner-exit");
    let lock = home.join("foreground.lock");
    let ready = home.join("ready");
    let cleanup = home.join("finishing");
    let finished = home.join("finished");
    let log = std::fs::File::create(home.join("owner.log")).unwrap();
    let mut command = env::command("python3", &home);
    command
        .args([
            "-I",
            "-c",
            r#"import fcntl,os,pathlib,signal,sys
signal.pthread_sigmask(signal.SIG_BLOCK,{signal.SIGTERM})
lock=open(sys.argv[1],'w')
fcntl.flock(lock,fcntl.LOCK_EX)
lock.write(str(os.getpid()))
lock.flush()
pathlib.Path(sys.argv[2]).write_text('ready')
signal.sigwait({signal.SIGTERM})
lock.close()
pathlib.Path(sys.argv[3]).write_text('finishing')
assert sys.stdin.buffer.read(1)==b'x'
pathlib.Path(sys.argv[4]).write_text('final owner write')
"#,
        ])
        .arg(&lock)
        .arg(&ready)
        .arg(&cleanup)
        .arg(&finished)
        .stdin(Stdio::piped())
        .stdout(log.try_clone().unwrap())
        .stderr(log);
    let mut owner = ChildGroup::spawn(&mut command).unwrap();
    wait::appears(
        "the owner holds its run lock",
        &ready,
        Duration::from_secs(5),
    );
    assert!(locked(&lock));
    let pid = owner.id();
    let start = service::started(pid).expect("the ready owner's start stamp");
    owner.terminate();
    wait::appears(
        "the owner released its run lock for cleanup",
        &cleanup,
        Duration::from_secs(5),
    );
    assert!(!locked(&lock));
    assert!(service::live(pid, start).unwrap());
    assert!(!finished.exists());
    let error = wait_foreground(
        "fixture",
        &lock,
        || service::live(pid, start),
        Duration::ZERO,
    )
    .expect_err("lock release acknowledged the still live owner");
    assert!(error.to_string().contains("didn't stop"), "{error:#}");

    // A real failed read stands in for an unreadable process record.
    // Failed observation must remain an error, never an exited owner.
    let error = wait_foreground(
        "fixture",
        &lock,
        || {
            std::fs::read_to_string(home.path())?;
            Ok(false)
        },
        Duration::ZERO,
    )
    .expect_err("a failed owner observation acknowledged stop");
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .unwrap()
            .raw_os_error(),
        Some(libc::EISDIR)
    );

    // A reused number must not be mistaken for the captured owner.
    assert!(!service::live(pid, start.wrapping_add(1)).unwrap());
    owner.take_stdin().unwrap().write_all(b"x").unwrap();
    wait::eventually("the captured owner exited", Duration::from_secs(5), || {
        !service::live(pid, start).unwrap()
    });
    assert_eq!(
        std::fs::read_to_string(&finished).unwrap(),
        "final owner write"
    );
    // The child is deliberately unreaped here. Linux still exposes its
    // start stamp as a zombie, but it can no longer perform any writes.
    #[cfg(target_os = "linux")]
    assert_eq!(service::started(pid), Some(start));
    wait_foreground(
        "fixture",
        &lock,
        || service::live(pid, start),
        Duration::ZERO,
    )
    .unwrap();
    let status = wait::eventually(
        "the owner's exit is observed",
        Duration::from_secs(5),
        || owner.try_status().unwrap(),
    );
    assert!(status.success());
    owner.stop();
    assert!(!service::live(pid, start).unwrap());
}
