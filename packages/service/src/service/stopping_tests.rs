//! Stopping a service whose manager refuses: it's stopped only once the
//! manager says it no longer runs, and its file is kept until then.
use super::*;
use std::time::Duration;

const LABEL: &str = "link.stopping-fixture";
const UNIT: &str = "lnk-stopping-fixture.service";

/// Refuses to disable a unit, stops one where `$HOME/stops` is or kills
/// one where `$HOME/killable` is, and says its state in `$HOME/state`;
/// reaches no bus where that isn't there, nor one it isn't sent to where
/// `$HOME/listens` names another.
const SYSTEMCTL: &str = r#"#!/bin/sh
[ ! -f "$HOME/listens" ] || [ "$XDG_RUNTIME_DIR" = "$HOME/$(cat "$HOME/listens")" ] || rm -f "$HOME/state"
[ -f "$HOME/state" ] || { echo 'Failed to connect to bus: No medium found' >&2; exit 1; }
case "$2" in
is-active) cat "$HOME/state"; [ "$(cat "$HOME/state")" = active ] ;;
stop) [ -f "$HOME/stops" ] && echo inactive > "$HOME/state" ;;
kill) [ "$3" = --signal=SIGKILL ] && [ -f "$HOME/killable" ] && echo failed > "$HOME/state" ;;
daemon-reload) ;;
*) echo "Failed to $2 unit" >&2; exit 1 ;;
esac
"#;

/// Refuses to unload a job, which is loaded where `$HOME/loaded` is, and
/// kills one where `$HOME/killable` is.
const LAUNCHCTL: &str = r#"#!/bin/sh
[ "$1 $2" = "kill SIGKILL" ] && [ -f "$HOME/killable" ] && exec rm "$HOME/loaded"
[ "$1" = print ] || { echo "Boot-out failed: 5: Input/output error" >&2; exit 5; }
[ -f "$HOME/loaded" ]
"#;

#[test]
#[ignore = "private subprocess entry for stopping a service"]
fn entry() {
    let stopped = match std::env::var("LNK_TEST_STOPPING").unwrap().as_str() {
        "launchd" => launchd::unload_within(LABEL, Duration::from_millis(200)),
        _ => stop(LABEL, UNIT),
    };
    let ended = match stopped {
        Ok(()) => "yes".to_string(),
        Err(err) => format!("no: {err:#}"),
    };
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    std::fs::write(home.join("ended"), ended).unwrap();
}

/// A user whose service's unit is installed, with stand-ins for its
/// managers.
struct User(link_test_kit::TempDir);

impl User {
    fn new(name: &str) -> User {
        let home = link_test_kit::TempDir::new(name);
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::create_dir_all(home.join("config/systemd/user")).unwrap();
        for (program, text) in [("systemctl", SYSTEMCTL), ("launchctl", LAUNCHCTL)] {
            link_test_kit::write_program(&home.join("bin").join(program), text).unwrap();
        }
        let user = User(home);
        std::fs::write(user.unit(), "[Service]\n").unwrap();
        user
    }

    fn unit(&self) -> PathBuf {
        self.0.join("config/systemd/user").join(UNIT)
    }

    fn with(self, file: &str, text: &str) -> User {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self
    }

    /// What stopping the service with `manager` ended with.
    fn stops(&self, manager: &str) -> String {
        let mut command =
            link_test_kit::env::command(link_secretive::process::program().unwrap(), &self.0);
        command
            .args([
                "--exact",
                "service::stopping_tests::entry",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.0.join("bin").display()),
            )
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_RUNTIME_DIR", self.0.join("run"))
            .env("LNK_TEST_USER_RUNTIME", self.0.join("own-run"))
            .env("LNK_SERVICES", "1")
            .env("LNK_TEST_STOPPING", manager);
        let child = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
        link_test_kit::eventually("stopping the service", Duration::from_secs(20), || {
            child.try_status().unwrap().is_some()
        });
        std::fs::read_to_string(self.0.join("ended")).unwrap()
    }
}

#[test]
fn a_service_still_running_is_not_stopped_and_keeps_its_file() {
    let user = User::new("stopping-active").with("state", "active\n");
    let ended = user.stops("systemd");
    assert!(ended.starts_with("no:"), "{ended}");
    assert!(ended.contains("still runs"), "{ended}");
    assert!(user.unit().exists(), "the file that stops it is gone");
}

/// Disabling a unit whose file is gone is refused, and stops nothing.
#[test]
fn a_service_that_cannot_be_disabled_is_still_stopped() {
    let user = User::new("stopping-undisabled")
        .with("state", "active\n")
        .with("stops", "");
    assert_eq!(user.stops("systemd"), "yes");
    assert!(!user.unit().exists());
}

/// One its manager can't end when asked is killed by it.
#[test]
fn a_service_that_will_not_stop_is_killed() {
    let user = User::new("stopping-killed")
        .with("state", "deactivating\n")
        .with("killable", "");
    assert_eq!(user.stops("systemd"), "yes");
    assert!(!user.unit().exists());
    let user = User::new("stopping-killed-job")
        .with("loaded", "")
        .with("killable", "");
    assert_eq!(user.stops("launchd"), "yes");
}

/// A runtime folder of the user's own making has no systemd in it, while
/// theirs listens where every user's does.
#[test]
fn a_service_is_looked_for_where_the_users_systemd_listens() {
    let user = User::new("stopping-elsewhere")
        .with("run/x", "")
        .with("own-run/systemd/private", "")
        .with("listens", "own-run")
        .with("state", "active\n");
    let ended = user.stops("systemd");
    assert!(ended.contains("still runs"), "{ended}");
    assert!(user.unit().exists(), "the file that stops it is gone");
}

/// A detached service whose record can't be read may still run: no one
/// can say which process it is.
#[cfg(target_os = "linux")]
#[test]
fn a_detached_service_with_an_unreadable_record_is_not_stopped() {
    let user = User::new("stopping-detached");
    let record = crate::guest::service_dir(&user.0.join(".lnk"), UNIT)
        .unwrap()
        .join("detached.json");
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(&record, "{").unwrap();
    let ended = user.stops("systemd");
    assert!(ended.contains("detached.json"), "{ended}");
    assert!(user.unit().exists() && record.exists());
}

#[test]
fn a_service_never_started_is_stopped_already() {
    let user = User::new("stopping-inactive").with("state", "inactive\n");
    assert_eq!(user.stops("systemd"), "yes");
    assert!(!user.unit().exists());
}

/// systemd is running for this user and can't be asked.
#[test]
fn a_service_nobody_can_ask_about_is_not_stopped() {
    let user = User::new("stopping-unreachable").with("run/systemd/private", "");
    let ended = user.stops("systemd");
    assert!(ended.starts_with("no:"), "{ended}");
    assert!(user.unit().exists(), "the file that stops it is gone");
}

/// No systemd runs for this user, so none runs their service.
#[test]
fn a_user_with_no_manager_has_nothing_of_its_to_stop() {
    let user = User::new("stopping-no-manager");
    assert_eq!(user.stops("systemd"), "yes");
    assert!(!user.unit().exists());
}

#[test]
fn a_job_launchd_keeps_loaded_is_not_stopped() {
    let user = User::new("stopping-loaded").with("loaded", "");
    let ended = user.stops("launchd");
    assert!(ended.starts_with("no:"), "{ended}");
    let user = User::new("stopping-unloaded");
    assert_eq!(user.stops("launchd"), "yes");
}

/// Says a job's process (`$HOME/main`) while it's loaded, and, asked to
/// unload it, ends that process alone and forgets the job, as launchd does.
/// Where `$HOME/breaks` is, what the job started can't be told once it has.
const LETS_GO: &str = r#"#!/bin/sh
case "$1" in
print) [ -f "$HOME/loaded" ] && echo "	pid = $(cat "$HOME/main")" ;;
bootout)
  [ -f "$HOME/loaded" ] || exit 3
  kill "$(cat "$HOME/main")" && rm "$HOME/loaded"
  [ ! -f "$HOME/breaks" ] || { mkdir -p "$HOME/.lnk/safe/link" && echo > "$HOME/.lnk/safe/link/apart"; } ;;
esac
"#;

/// launchd forgets a job once its own process ends: a program the job ran
/// in a session of its own, ignoring a stop, is still looked for and
/// ended before the job is said to be stopped.
#[test]
fn what_a_job_launchd_let_go_left_running_is_ended() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", ""]) {
        return;
    }
    let user = User::new("stopping-left").with("loaded", "");
    let (_job, left) = user.runs_apart();
    assert_eq!(user.stops("launchd"), "yes");
    assert!(!left.runs(), "said to be stopped, and what it ran runs on");
}

/// A stop that couldn't see to what a job left, and is asked again once
/// launchd has forgotten the job, still knows it: never said to be stopped
/// while it runs.
#[test]
fn what_a_failed_stop_left_is_known_to_the_next() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", ""]) {
        return;
    }
    let user = User::new("stopping-left-again")
        .with("loaded", "")
        .with("breaks", "");
    let (_job, left) = user.runs_apart();
    let first = user.stops("launchd");
    assert!(first.starts_with("no:"), "{first}");
    assert!(left.runs() && !user.0.join("loaded").exists(), "{first}");
    std::fs::remove_file(user.0.join(".lnk/safe/link/apart")).unwrap();
    assert_eq!(user.stops("launchd"), "yes");
    assert!(!left.runs(), "said to be stopped, and what it ran runs on");
    // Known no longer, once it's gone.
    let known = std::fs::read_dir(user.0.join("run/lnk/left"));
    assert_eq!(known.unwrap().count(), 0);
}

/// A process a job of this test's left in a session of its own, by its
/// number and start: ended with the test.
struct Left(u32, u64);

impl Left {
    fn runs(&self) -> bool {
        crate::live(self.0, self.1).unwrap()
    }
}

impl Drop for Left {
    fn drop(&mut self) {
        if self.runs() {
            // SAFETY: a signal to the process this test's own job started.
            unsafe { libc::kill(self.0 as i32, libc::SIGKILL) };
        }
    }
}

impl User {
    /// A job launchd has, and what it runs in a session of its own, which
    /// ignores a stop.
    fn runs_apart(&self) -> (link_test_kit::ChildGroup, Left) {
        link_test_kit::write_program(&self.0.join("bin/launchctl"), LETS_GO).unwrap();
        let left = self.0.join("left");
        let mut job = link_test_kit::env::command("/usr/bin/python3", &self.0);
        job.args([
            "-Ic",
            r#"
import os, signal, sys, time
if os.fork() == 0:
    os.setsid()
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    with open(sys.argv[1] + ".part", "w") as said:
        said.write(str(os.getpid()))
    os.rename(sys.argv[1] + ".part", sys.argv[1])
    time.sleep(120)
    os._exit(0)
time.sleep(120)
"#,
        ])
        .arg(&left);
        let job = link_test_kit::ChildGroup::spawn(&mut job).unwrap();
        std::fs::write(self.0.join("main"), job.id().to_string()).unwrap();
        link_test_kit::wait::appears("what the job runs", &left, Duration::from_secs(10));
        let left: u32 = std::fs::read_to_string(&left).unwrap().parse().unwrap();
        (job, Left(left, crate::started(left).expect("it runs")))
    }
}
