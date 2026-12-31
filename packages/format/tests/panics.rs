//! A panic anywhere in a command is said once: the command's own as its
//! report, any other on standard error as it happens, in the form the
//! process logs in, however the code around it caught it.

link_test_kit::program!(system);

use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::Stdio;
use std::time::Duration;

use link_format::{Done, sentence};
use link_test_kit::{TempDir, env, process, wait};

const CHILD: &str = "a_command_with_a_panic";
const MODE: &str = "LNK_PANICS_MODE";
/// How long a panic on the command's own thread is held, in milliseconds.
const HELD: &str = "LNK_PANICS_HELD_MS";

const DEADLINE: Duration = Duration::from_secs(20);

/// How a panic that isn't the command's own is said.
const SAID: &str = "Something inside Link went wrong on the thread";
/// How the command's own is.
const REPORTED: &str = "Something inside Link went wrong.";

/// Waits as a service does, until the test closes its standard input.
fn serve() {
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}

/// Panics with `message` where a caller catches it, as a runtime catches
/// a task's.
fn caught(message: &str) {
    let task = catch_unwind(AssertUnwindSafe(|| panic!("{message}")));
    assert!(task.is_err());
}

/// The panic a thread of the command ends in, as its caller sees it.
fn on_a_thread(name: &str, message: &'static str) {
    let ended = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || panic!("{message}"))
        .unwrap()
        .join();
    assert!(ended.is_err());
}

extern "C" fn cannot_unwind() {
    panic!("the callback stopped");
}

/// One command, with the panic [`MODE`] names: run only by [`command`].
#[test]
#[ignore = "the child of the tests here"]
fn a_command_with_a_panic() {
    let mode = std::env::var(MODE).unwrap();
    if mode == "daemon" {
        link_format::daemon::logs();
    }
    if mode == "agent-log" {
        link_format::log::to_stderr(None);
    }
    link_format::run(|out| {
        match mode.as_str() {
            "thread" | "daemon" | "agent-log" => {
                on_a_thread("lnk-job", "the job stopped");
                serve();
            }
            "task" => {
                caught("the task stopped");
                serve();
            }
            "task-then-end" => caught("the task stopped"),
            "own" => panic!("the command stopped"),
            "task-then-own" => {
                caught("the task stopped");
                panic!("the command stopped");
            }
            "resumed" => {
                let task = catch_unwind(|| panic!("the command stopped"));
                std::panic::resume_unwind(task.unwrap_err());
            }
            "raised-again" => {
                let job = std::thread::spawn(|| panic!("the job stopped"));
                std::panic::resume_unwind(job.join().unwrap_err());
            }
            "stopped" | "stopped-undoing" => {
                let mut steps = link_format::Steps::new(1);
                out.step(&mut steps, link_format::phrase!("Pulling"));
                let undone = |said| link_format::Note(said);
                let _undoing = (mode == "stopped-undoing").then(|| {
                    out.on_stop(
                        undone(sentence!("Undoing it.")),
                        undone(sentence!("It's left undone.")),
                    )
                });
                caught("the task stopped");
                eprintln!("ready");
                loop {
                    std::thread::park();
                }
            }
            "nested" => {
                link_format::run(|_| panic!("the inner command stopped"));
                on_a_thread("lnk-job", "the job stopped");
                panic!("the command stopped");
            }
            "cannot-unwind" => cannot_unwind(),
            "secret" => on_a_thread(
                "lnk-job",
                "it failed\nwith password=\x1b[2Jhunter2-never-shown",
            ),
            "control" => on_a_thread("lnk-job", "the job\x1b[2J\nstopped\u{202E}"),
            other => unreachable!("{other}"),
        }
        Ok(Done::success(sentence!("It ended.")))
    });
}

/// What the command in `mode` says on standard error: read once it has
/// said `serving` while it still runs, when given, and else at its end. A
/// panic it holds is held for a moment when it's to be said while it runs,
/// and else past the test's end, so only the command's own end says it.
fn said(mode: &str, serving: Option<&str>) -> String {
    let held = if serving.is_some() { "1" } else { "600000" };
    let home = TempDir::new("panics");
    let log = home.join("stderr");
    let mut child = env::command(link_secretive::process::program().unwrap(), home.path())
        .args(["--ignored", "--exact", CHILD, "--nocapture"])
        .env(MODE, mode)
        .env(HELD, held)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log).unwrap())
        .spawn()
        .unwrap();
    let read = || std::fs::read_to_string(&log).unwrap();
    if let Some(line) = serving {
        wait::eventually("the panic said while it serves", DEADLINE, || {
            read().contains(line)
        });
    }
    drop(child.stdin.take());
    wait::exited("the command ending", &mut child, DEADLINE);
    read()
}

/// What the command in `mode` says as Ctrl-C ends it, sent once it has
/// said each of `after` in turn.
fn interrupted(mode: &str, after: &[&str]) -> String {
    let home = TempDir::new("panics");
    let log = home.join("stderr");
    let mut command = env::command(link_secretive::process::program().unwrap(), home.path());
    command
        .args(["--ignored", "--exact", CHILD, "--nocapture"])
        .env(MODE, mode)
        .env(HELD, "600000")
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log).unwrap());
    let child = process::ChildGroup::spawn(&mut command).unwrap();
    let read = || std::fs::read_to_string(&log).unwrap();
    for line in after {
        wait::eventually("the command ready for Ctrl-C", DEADLINE, || {
            read().contains(line)
        });
        // SAFETY: a plain signal to a child this test holds.
        assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
    }
    let status = wait::eventually("Ctrl-C ending the command", DEADLINE, || {
        child.try_status().unwrap()
    });
    assert_eq!(status.code(), Some(130), "{status:?}: {}", read());
    read()
}

/// How many times `text` says `what`.
fn times(text: &str, what: &str) -> usize {
    text.matches(what).count()
}

#[test]
fn a_threads_panic_is_said_with_its_place_while_the_command_runs() {
    let text = said("thread", Some("the job stopped"));
    assert_eq!(times(&text, "the job stopped"), 1, "{text}");
    assert!(text.contains(&format!("{SAID} lnk-job, at ")), "{text}");
    assert!(text.contains("tests/panics.rs:"), "{text}");
    assert!(!text.contains(REPORTED), "{text}");
}

#[test]
fn a_daemons_panic_is_a_line_of_its_log() {
    let text = said("daemon", Some("the job stopped"));
    let line = text.lines().find(|l| l.contains("the job stopped"));
    let line = line.unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains(&format!("Z ERROR {SAID} lnk-job")), "{text}");
    assert_eq!(times(&text, "the job stopped"), 1, "{text}");
}

#[test]
fn an_agents_panic_is_a_record_of_its_log() {
    let text = said("agent-log", Some("the job stopped"));
    let line = text.lines().find(|l| l.contains("the job stopped"));
    let line = line.unwrap_or_else(|| panic!("{text}"));
    assert!(
        line.starts_with('{') && line.contains(r#""level":"error""#),
        "{text}"
    );
    assert_eq!(times(&text, "the job stopped"), 1, "{text}");
}

/// A task of a runtime that runs on the command's own thread.
#[test]
fn a_panic_caught_on_the_commands_thread_is_said_while_the_command_runs() {
    let text = said("task", Some("the task stopped"));
    assert_eq!(times(&text, "the task stopped"), 1, "{text}");
    assert!(text.contains(SAID) && !text.contains(REPORTED), "{text}");
}

#[test]
fn a_panic_caught_as_the_command_ends_is_still_said() {
    let text = said("task-then-end", None);
    assert_eq!(times(&text, "the task stopped"), 1, "{text}");
    assert!(text.contains(SAID) && !text.contains(REPORTED), "{text}");
}

#[test]
fn the_commands_own_panic_is_its_report_alone() {
    for mode in ["own", "resumed"] {
        let text = said(mode, None);
        assert_eq!(times(&text, REPORTED), 1, "{mode}: {text}");
        assert!(!text.contains(SAID), "{mode}: {text}");
        assert!(text.contains("tests/panics.rs:"), "{mode}: {text}");
    }
}

/// A thread's panic its caller raises again was said as it happened: the
/// command's report is of it, so it has its place too.
#[test]
fn a_threads_panic_raised_again_is_said_once_and_its_report_has_its_place() {
    let text = said("raised-again", None);
    assert_eq!(times(&text, SAID), 1, "{text}");
    assert_eq!(times(&text, REPORTED), 1, "{text}");
    let (_, report) = text.split_once(REPORTED).unwrap();
    assert!(report.contains("tests/panics.rs:"), "{text}");
}

/// Ctrl-C ends the process with no command's end to say what's held.
#[test]
fn a_panic_held_as_ctrl_c_ends_the_command_is_said() {
    for (mode, after) in [
        ("stopped", &["ready"][..]),
        ("stopped-undoing", &["ready", "Undoing it."]),
    ] {
        let text = interrupted(mode, after);
        assert_eq!(times(&text, "the task stopped"), 1, "{mode}: {text}");
        assert!(text.contains(SAID), "{mode}: {text}");
    }
}

#[test]
fn a_panic_caught_before_the_commands_own_is_said_beside_its_report() {
    let text = said("task-then-own", None);
    assert_eq!(times(&text, SAID), 1, "{text}");
    assert_eq!(times(&text, "the task stopped"), 1, "{text}");
    assert_eq!(times(&text, REPORTED), 1, "{text}");
}

#[test]
fn a_command_inside_another_leaves_the_outer_ones_panics_said() {
    let text = said("nested", None);
    assert_eq!(times(&text, REPORTED), 2, "{text}");
    assert_eq!(times(&text, "the job stopped"), 1, "{text}");
    assert_eq!(times(&text, SAID), 1, "{text}");
}

/// The process aborts there, before any report.
#[test]
fn a_panic_that_cannot_unwind_is_said_before_the_process_ends() {
    let text = said("cannot-unwind", None);
    assert_eq!(times(&text, "the callback stopped"), 1, "{text}");
    assert!(text.contains(SAID), "{text}");
}

#[test]
fn a_panics_message_shows_no_secret_and_no_control_character() {
    let text = said("secret", None);
    assert!(text.contains(SAID) && text.contains("<left out>"), "{text}");
    assert!(!text.contains("hunter2"), "{text}");
    let text = said("control", None);
    assert!(text.contains("the job[2J / stopped."), "{text}");
    assert!(!text.contains(['\x1b', '\u{202E}']), "{text:?}");
}
