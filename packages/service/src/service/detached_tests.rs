//! A user with no systemd user manager (SSH without lingering, WSL, a
//! container): `systemctl --user` can't reach a bus, and a service runs
//! as a detached process of the user instead.
use super::*;
use std::{io::Read, time::Duration};

const LABEL: &str = "link.detached-fixture";
const UNIT: &str = "lnk-detached-fixture.service";

fn job() -> Job {
    let home = link_files::home_dir();
    Job {
        argv: vec!["/bin/sleep".into(), "120".into()],
        env: Default::default(),
        workdir: home.clone(),
        log: home.join("job.log"),
    }
}

#[test]
#[ignore = "private subprocess entry: what one command does with no user manager"]
fn entry() {
    match std::env::var("LNK_TEST_DETACHED_STEP").unwrap().as_str() {
        "start" => {
            start(LABEL, UNIT, &job()).unwrap();
            assert!(running(LABEL, UNIT), "running after start");
            let status = status(LABEL, UNIT);
            std::fs::write(
                link_files::home_dir().join("pid"),
                status.pid.expect("a pid").to_string(),
            )
            .unwrap();
        }
        "stop" => {
            assert!(running(LABEL, UNIT), "running before stop");
            stop(LABEL, UNIT).unwrap();
            assert!(!running(LABEL, UNIT), "running after stop");
            assert_eq!(status(LABEL, UNIT).pid, None);
        }
        step => panic!("unknown step {step}"),
    }
}

/// Whether process `pid` exists and hasn't ended (a zombie is ended).
fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| {
            stat.rsplit_once(')')
                .map(|(_, r)| r.trim_start().to_string())
        })
        .is_some_and(|rest| !rest.starts_with('Z') && !rest.starts_with('X'))
}

/// Ends the job when the test does, whatever happened.
struct Reap(u32);
impl Drop for Reap {
    fn drop(&mut self) {
        // SAFETY: a signal to the group the fixture's job leads.
        unsafe { libc::kill(-(self.0 as i32), libc::SIGKILL) };
    }
}

/// One step, in a process of its own as one `lnk` command is, with a
/// `systemctl` that says what it says with no user manager.
fn step(home: &std::path::Path, bin: &std::path::Path, step: &str) -> String {
    let mut command = link_test_kit::env::command(std::env::current_exe().unwrap(), home);
    command
        .args([
            "--exact",
            "service::detached_tests::entry",
            "--ignored",
            "--nocapture",
        ])
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("LNK_SERVICES", "1")
        .env("LNK_TEST_DETACHED_STEP", step)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
    let mut status = None;
    link_test_kit::eventually(step, Duration::from_secs(20), || {
        status = child.try_status().unwrap();
        status.is_some()
    });
    let mut output = String::new();
    child
        .take_stdout()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    child
        .take_stderr()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    assert!(status.unwrap().success(), "{step}: {output}");
    output
}

#[test]
fn without_a_user_manager_a_started_service_runs_until_stopped() {
    let home = link_test_kit::TempDir::new("detached-service");
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    link_test_kit::write_program(
        &bin.join("systemctl"),
        "#!/bin/sh\necho 'Failed to connect to bus: No medium found' >&2\nexit 1\n",
    )
    .unwrap();

    step(&home, &bin, "start");
    let pid: u32 = std::fs::read_to_string(home.join("pid"))
        .unwrap()
        .parse()
        .unwrap();
    let _reap = Reap(pid);
    // The command that started it has ended; the service is still there.
    assert!(alive(pid), "the job ended with the command that started it");

    step(&home, &bin, "stop");
    link_test_kit::eventually("the job to end", Duration::from_secs(10), || !alive(pid));
}
