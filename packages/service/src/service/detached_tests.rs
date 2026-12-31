//! A user with no systemd user manager (SSH without lingering, WSL, a
//! container): `systemctl --user` can't reach a bus, and a service runs
//! as a detached process of the user instead.
use super::*;
use std::{io::Read, time::Duration};

const LABEL: &str = "link.detached-fixture";
const UNIT: &str = "lnk-detached-fixture.service";

fn job() -> Job {
    let home = link_files::home_dir();
    let script = home.join("job.sh");
    Job {
        argv: match script.exists() {
            true => vec!["/bin/sh".into(), script.display().to_string()],
            false => vec!["/bin/sleep".into(), "120".into()],
        },
        env: Default::default(),
        workdir: home.clone(),
        log: home.join("job.log"),
    }
}

/// A program that fails is named by its line alone: what it was given to
/// run with is no one's to read in an error or a log.
#[test]
fn a_failed_program_is_named_without_its_variables() {
    let mut command = link_secretive::process::command("/bin/sh");
    command
        .env("LNK_TEST_GIVEN", "given")
        .args(["-c", "echo no >&2; exit 3"]);
    let failed = format!("{:#}", run(&mut command).expect_err("it exits with 3"));
    assert!(failed.ends_with("failed: no"), "{failed}");
    assert!(failed.contains("/bin/sh"), "{failed}");
    assert!(!failed.contains("LNK_TEST_GIVEN"), "{failed}");
    assert!(!failed.contains("PATH="), "{failed}");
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
        // A stop beside another start or stop, whatever they leave.
        "stop-beside" => stop(LABEL, UNIT).unwrap(),
        "bare" => bare_life(),
        "hidden" => hidden(),
        "leftover" => leftover(),
        "unwritten" => unwritten(),
        // As on a full disk: no file may hold anything new.
        "stop-full" => {
            short(0);
            stop(LABEL, UNIT).unwrap();
        }
        "killed" => killed(),
        "stop-short" => {
            detached::stop_within(UNIT, true, true, Duration::from_millis(200)).unwrap()
        }
        step => panic!("unknown step {step}"),
    }
}

/// Everything Link asks of a service on a machine with no `systemctl`: a
/// start at boot, a start, its state, an idle pause and its waking, the
/// stop, and what a stop for good leaves to systemd.
fn bare_life() {
    start_at_boot("lnk-boot-fixture.service", &job()).unwrap();
    keep_after_logout("Your agent");
    start(LABEL, UNIT, &job()).unwrap();
    let pid = status(LABEL, UNIT).pid.expect("a pid");
    std::fs::write(link_files::home_dir().join("pid"), pid.to_string()).unwrap();
    let services = vec![(LABEL.to_string(), UNIT.to_string())];
    assert_eq!(running_each(&services), [true]);
    assert_eq!(status_each(&services)[0].pid, Some(pid));
    pause(LABEL, UNIT).unwrap();
    assert!(!running(LABEL, UNIT), "running while paused");
    resume(LABEL, UNIT).unwrap();
    assert!(running(LABEL, UNIT), "not woken");
    forget_at_boot("lnk-boot-fixture.service").unwrap();
    stop(LABEL, UNIT).unwrap();
    assert_eq!(running_each(&services), [false]);
    forget(&[UNIT]);
    // One that never ran detached has nothing to pause.
    pause(LABEL, "lnk-never-fixture.service").unwrap();
}

/// What a start, a pause and a stop do where systemd runs and its
/// `systemctl` isn't on the `PATH`.
fn hidden() {
    let failed = |done: anyhow::Result<()>| format!("{:#}", done.expect_err("systemd runs"));
    let said = failed(start(LABEL, UNIT, &job()));
    assert!(said.contains("systemctl isn't on the PATH"), "{said}");
    assert!(!detached_is(UNIT), "a copy started beside systemd's");
    failed(pause(LABEL, UNIT));
    failed(stop(LABEL, UNIT));
    assert!(unit_path_of(UNIT).exists(), "its unit file is gone");
}

/// What a stop and a pause do once the job's process has ended and one it
/// started, in its group, hasn't.
fn leftover() {
    let home = link_files::home_dir();
    let stopping = || detached::stop_within(UNIT, true, true, Duration::from_millis(50));
    start(LABEL, UNIT, &job()).unwrap();
    let main = status(LABEL, UNIT).pid.expect("a pid");
    std::fs::write(home.join("pid"), main.to_string()).unwrap();
    std::fs::write(home.join("may-end"), "").unwrap();
    // This process started it, so it's reaped here once it ends.
    link_test_kit::eventually("the job's process to go", Duration::from_secs(10), || {
        !std::path::Path::new(&format!("/proc/{main}")).exists()
    });
    let said = format!("{:#}", stopping().expect_err("one of its processes runs"));
    let kill = format!("pkill -KILL -s {main}");
    assert!(said.contains(&format!("process session {main}")), "{said}");
    assert!(said.contains(&kill), "{said}");
    assert!(running(LABEL, UNIT), "what runs is said not to");
    // Never asleep with it running, nor started again beside it: its
    // record is all that names it.
    let paused = detached::stop_within(UNIT, true, false, Duration::from_millis(50));
    let woken = resume(LABEL, UNIT);
    for (what, done) in [("a pause", paused), ("a wake", woken)] {
        let said = format!("{:#}", done.expect_err(what));
        assert!(said.contains(&kill), "{what}: {said}");
    }
    assert!(stopping().is_err(), "the session is forgotten");
    // What it says to do works.
    let killed = link_test_kit::env::command("/bin/sh", &home)
        .args(["-c", &kill])
        .status();
    assert!(killed.unwrap().success());
    stop(LABEL, UNIT).unwrap();
    assert!(!detached_is(UNIT), "it's still known");
}

/// A start whose record can't be written, as on a full disk: files may
/// be too short for it, and long enough for every other record.
fn unwritten() {
    let mut job = job();
    job.env.insert("LONG".into(), "l".repeat(8192));
    short(4096);
    let said = format!("{:#}", detached::start(UNIT, &job).expect_err("no record"));
    assert!(said.contains("detached.json"), "{said}");
}

/// Keeps this process from writing a file longer than `most`.
fn short(most: u64) {
    let short = libc::rlimit {
        rlim_cur: most,
        rlim_max: most,
    };
    // SAFETY: this process's own limit, and its own signal for passing it.
    unsafe {
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
        assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &short), 0);
    }
}

/// A start killed before the job's process is written down.
fn killed() {
    let home = link_files::home_dir();
    let mut command = link_secretive::process::command("/bin/sh");
    command.arg(home.join("job.sh"));
    let kill = |pid: u32| {
        std::fs::write(home.join("pid"), pid.to_string())?;
        // SAFETY: a signal to this process.
        unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
        anyhow::bail!("it's still here")
    };
    crate::apart::start_known(&mut command, kill).unwrap();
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
    finish(&mut begin(home, bin, step), step)
}

/// Waits for the [`step`] `child` to end well: what it said.
fn finish(child: &mut link_test_kit::ChildGroup, step: &str) -> String {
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
    // Marked as its own, so its summary never reads as this test's.
    let said: String = output
        .lines()
        .map(|line| format!("fixture| {line}\n"))
        .collect();
    assert!(status.unwrap().success(), "{step}:\n{said}");
    output
}

/// [`step`], still going.
fn begin(home: &std::path::Path, bin: &std::path::Path, step: &str) -> link_test_kit::ChildGroup {
    let mut command =
        link_test_kit::env::command(link_secretive::process::program().unwrap(), home);
    command
        .args([
            "--exact",
            "service::detached_tests::entry",
            "--ignored",
            "--nocapture",
        ])
        .env("PATH", path(bin))
        .env("XDG_CONFIG_HOME", home.join("config"))
        // Whether a user's systemd listens is the step's own, never the
        // machine's.
        .env("LNK_TEST_USER_RUNTIME", home.join("runtime"))
        .env("LNK_SERVICES", "1")
        .env("MADE_UP", "1")
        .env("HTTPS_PROXY", "http://ended.example")
        .env("LNK_TEST_DETACHED_STEP", step)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    link_test_kit::ChildGroup::spawn(&mut command).unwrap()
}

/// The path a step has: its own programs, then the machine's, unless it
/// stands for a machine with no `systemctl`, which has its own alone.
fn path(bin: &std::path::Path) -> String {
    match bin.join("systemctl").exists() {
        true => format!("{}:/usr/bin:/bin", bin.display()),
        false => bin.display().to_string(),
    }
}

/// A plain container has no `systemctl` at all: its services run detached,
/// each call that would ask systemd does without it, and no line names it.
#[test]
fn a_machine_with_no_systemctl_runs_services_detached() {
    let home = link_test_kit::TempDir::new("detached-bare");
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink("/usr/bin/id", bin.join("id")).unwrap();
    let said = step(&home, &bin, "bare");
    let _reap = Reap(pid(&home));
    assert!(!said.contains("systemctl"), "{said}");
    assert!(!said.contains("os error"), "{said}");
}

/// A short `PATH`, as a script has, is no machine without systemd: with
/// one listening, nothing is started beside it or said to be stopped.
#[test]
fn a_systemctl_off_the_path_stops_nothing_while_systemd_listens() {
    let home = link_test_kit::TempDir::new("detached-hidden");
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink("/usr/bin/id", bin.join("id")).unwrap();
    std::fs::create_dir_all(home.join("runtime/systemd")).unwrap();
    std::fs::write(home.join("runtime/systemd/private"), "").unwrap();
    step(&home, &bin, "hidden");
}

/// A user's home, and its `systemctl`, which says what it says with no
/// user manager.
fn unmanaged(name: &str) -> (link_test_kit::TempDir, PathBuf) {
    let home = link_test_kit::TempDir::new(name);
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    link_test_kit::write_program(
        &bin.join("systemctl"),
        "#!/bin/sh\necho 'Failed to connect to bus: No medium found' >&2\nexit 1\n",
    )
    .unwrap();
    (home, bin)
}

/// The process the started service has.
fn pid(home: &std::path::Path) -> u32 {
    let pid = std::fs::read_to_string(home.join("pid")).unwrap();
    pid.parse().unwrap()
}

/// A job that ends only once it may, and says when it's asked.
const SLOW: &str = "trap ': > \"$HOME/asked\"; [ ! -e \"$HOME/may-end\" ] || exit' TERM\nwhile :; do sleep 0.02; done\n";

/// A job is given what a service manager would, never what else whoever
/// starts it has.
#[test]
fn a_job_is_given_nothing_of_whoever_starts_it() {
    let (home, bin) = unmanaged("detached-given");
    let job = "/usr/bin/env > \"$HOME/given.part\"\nmv \"$HOME/given.part\" \"$HOME/given\"\nexec sleep 120\n";
    std::fs::write(home.join("job.sh"), job).unwrap();
    step(&home, &bin, "start");
    let _reap = Reap(pid(&home));
    let at = home.join("given");
    link_test_kit::wait::appears("the job to say", &at, Duration::from_secs(10));
    let given = std::fs::read_to_string(at).unwrap();
    assert!(
        given.contains(&format!("HOME={}\n", home.display())),
        "{given}"
    );
    for name in ["MADE_UP", "HTTPS_PROXY", "LNK_SERVICES"] {
        assert!(!given.contains(name), "{given}");
    }
    step(&home, &bin, "stop");
}

/// A job that says it ran, and stays.
const SAYS: &str = "echo $$ > \"$HOME/ran\"\nexec sleep 120\n";

/// A service whose record can't be written never runs: nothing would
/// stop it.
#[test]
fn a_job_that_cant_be_written_down_never_runs() {
    let (home, bin) = unmanaged("detached-unwritten");
    std::fs::write(home.join("job.sh"), SAYS).unwrap();
    step(&home, &bin, "unwritten");
    let job = home.join("job.sh");
    let running = crate::processes().unwrap().into_iter().any(|(pid, _)| {
        std::fs::read(format!("/proc/{pid}/cmdline"))
            .is_ok_and(|line| String::from_utf8_lossy(&line).contains(&*job.to_string_lossy()))
    });
    assert!(!running && !home.join("ran").exists(), "it runs");
}

/// One whose starter is killed before it's written down never runs either.
#[test]
fn a_job_whose_start_is_killed_never_runs() {
    let (home, bin) = unmanaged("detached-start-killed");
    std::fs::write(home.join("job.sh"), SAYS).unwrap();
    let starting = begin(&home, &bin, "killed");
    link_test_kit::eventually("the start to end", Duration::from_secs(10), || {
        starting.try_status().unwrap().is_some()
    });
    let pid = pid(&home);
    let _reap = Reap(pid);
    link_test_kit::eventually("its process to end", Duration::from_secs(10), || {
        !alive(pid)
    });
    assert!(!home.join("ran").exists(), "it ran");
}

/// A stop killed while the service is still ending leaves it known, so
/// the next stop ends it.
#[test]
fn a_stop_cut_off_leaves_the_service_to_the_next() {
    let (home, bin) = unmanaged("detached-cut-off");
    std::fs::write(home.join("job.sh"), SLOW).unwrap();
    step(&home, &bin, "start");
    let pid = pid(&home);
    let _reap = Reap(pid);
    let stopping = begin(&home, &bin, "stop");
    link_test_kit::eventually("the stop to ask", Duration::from_secs(10), || {
        home.join("asked").exists()
    });
    drop(stopping);
    assert!(alive(pid), "it ended early");
    std::fs::write(home.join("may-end"), "").unwrap();
    step(&home, &bin, "stop");
    assert!(!alive(pid), "nothing knew it still ran");
}

/// A stop of a started service, held just after it asked the job to end,
/// while the job has ended and `meanwhile` is done; then let go on.
fn overtaken(name: &str, meanwhile: &str) -> (link_test_kit::TempDir, PathBuf) {
    let (home, bin) = unmanaged(name);
    std::fs::write(home.join("job.sh"), SLOW).unwrap();
    step(&home, &bin, "start");
    let first = pid(&home);
    let _reap = Reap(first);
    let mut stopping = begin(&home, &bin, "stop-beside");
    link_test_kit::eventually("the stop to ask", Duration::from_secs(10), || {
        home.join("asked").exists()
    });
    let group = -i32::try_from(stopping.id()).unwrap();
    // SAFETY: a signal to the group this test's own child leads.
    unsafe { libc::kill(group, libc::SIGSTOP) };
    std::fs::write(home.join("may-end"), "").unwrap();
    std::fs::remove_file(home.join("job.sh")).unwrap();
    step(&home, &bin, meanwhile);
    // SAFETY: as above.
    unsafe { libc::kill(group, libc::SIGCONT) };
    finish(&mut stopping, "stop-beside");
    assert!(!alive(first), "the stop left the service it was for");
    (home, bin)
}

/// A service started again while a stop waits for the one before is still
/// known once that stop is done, so the next stop ends it.
#[test]
fn a_service_started_during_a_stop_is_still_known_after_it() {
    let (home, bin) = overtaken("detached-start-in-stop", "start");
    let second = pid(&home);
    let _reap = Reap(second);
    assert!(alive(second), "the stop ended one started after it");
    step(&home, &bin, "stop");
    assert!(!alive(second), "nothing knew it still ran");
}

/// Of two stops at once, the one done last finds nothing to do.
#[test]
fn a_stop_overtaken_by_another_is_done_too() {
    overtaken("detached-two-stops", "stop-beside");
}

/// A program, as a harness is behind its proxy, in a group of its own of
/// the service's session, and ignoring a stop: its number is in `program`
/// once it runs. The job ends as `ends` says.
fn with_a_program(ends: &str) -> String {
    format!(
        r#"exec /usr/bin/python3 -Ic '
import os, signal, time
home = os.environ["HOME"]
if os.fork() == 0:
    os.setpgid(0, 0)
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    with open(home + "/program.part", "w") as said:
        said.write(str(os.getpid()))
    os.rename(home + "/program.part", home + "/program")
    time.sleep(120)
    os._exit(0)
while not os.path.exists(home + "/program") or {ends}:
    time.sleep(0.02)
'
"#
    )
}

/// The program [`with_a_program`]'s job runs, ended with the test.
fn program(home: &std::path::Path) -> u32 {
    let at = home.join("program");
    link_test_kit::wait::appears("the program to run", &at, Duration::from_secs(10));
    std::fs::read_to_string(at).unwrap().parse().unwrap()
}

/// A stop once the job's process ended, with another of its session still
/// there, in its group or one of its own, says so and how to end it, and
/// keeps the service known.
#[test]
fn a_stop_never_forgets_what_the_job_left_running() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", ""])
        || !link_test_kit::gate::program("pkill", &["-V"])
    {
        return;
    }
    let same = "sleep 120 &\nuntil [ -e \"$HOME/may-end\" ]; do sleep 0.02; done\n";
    let own = with_a_program(r#"not os.path.exists(home + "/may-end")"#);
    for job in [same, own.as_str()] {
        let (home, bin) = unmanaged("detached-leftover");
        std::fs::write(home.join("job.sh"), job).unwrap();
        step(&home, &bin, "leftover");
    }
}

/// A stop ends every group of the service's session: a program that
/// ignores it, in a group its proxy made for it, never runs on once its
/// proxy ended and the stop said it's done.
#[test]
fn a_stop_ends_a_program_in_a_group_of_its_own() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", ""]) {
        return;
    }
    let (home, bin) = unmanaged("detached-own-group");
    std::fs::write(home.join("job.sh"), with_a_program("True")).unwrap();
    step(&home, &bin, "start");
    let program = program(&home);
    let _reap = (Reap(pid(&home)), Reap(program));
    step(&home, &bin, "stop-short");
    assert!(!alive(program), "stopped, and its program runs on");
}

#[test]
fn without_a_user_manager_a_started_service_runs_until_stopped() {
    let (home, bin) = unmanaged("detached-service");

    step(&home, &bin, "start");
    let pid = pid(&home);
    let _reap = Reap(pid);
    // The command that started it has ended; the service is still there.
    assert!(alive(pid), "the job ended with the command that started it");

    step(&home, &bin, "stop");
    link_test_kit::eventually("the job to end", Duration::from_secs(10), || !alive(pid));
}

/// A service whose own process `/proc` only hides from this user is never
/// said to have ended, and the way to end it ends that process too.
#[test]
fn a_hidden_process_is_not_called_ended() {
    let hidden = detached::left(UNIT, 41, true);
    assert!(!hidden.contains("ended"), "{hidden}");
    assert!(hidden.contains("kill -KILL 41"), "{hidden}");
    assert!(detached::left(UNIT, 41, false).contains("own process ended"));
}

/// A stop that can keep nothing, as on a full disk, and one that finds an
/// earlier stop's record torn, end the service all the same.
#[test]
fn a_stop_needs_no_room_and_no_record_that_reads() {
    let (home, bin) = unmanaged("detached-full");
    for (stopping, torn) in [("stop-full", false), ("stop", true)] {
        step(&home, &bin, "start");
        let pid = pid(&home);
        let _reap = Reap(pid);
        let runtime = link_test_kit::env::made_runtime(&home).join("lnk");
        let left = link_files::layout::Runtime::Left.at(&runtime);
        if torn {
            std::fs::create_dir_all(&left).unwrap();
            std::fs::write(left.join(format!("{UNIT}.json")), "").unwrap();
        }
        step(&home, &bin, stopping);
        assert!(!alive(pid), "{stopping}: it runs on");
        let kept = std::fs::read_dir(&left).into_iter().flatten();
        let kept: Vec<_> = kept.map(|entry| entry.unwrap().file_name()).collect();
        assert!(kept.is_empty(), "{stopping}: {kept:?} stays");
    }
}
