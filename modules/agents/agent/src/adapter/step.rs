//! An adapter's command as it runs ([`Step`]): wrapped in its sandbox,
//! with its environment, in its home.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// An adapter's command as it runs: wrapped in its sandbox, with its
/// environment, in its home.
pub struct Step {
    pub(super) argv: Vec<String>,
    pub(super) env: BTreeMap<String, String>,
    pub(super) dir: PathBuf,
}

impl Step {
    pub(super) fn command(&self) -> Command {
        let mut command = link_secretive::process::command(&self.argv[0]);
        command
            .args(&self.argv[1..])
            .env_clear()
            .envs(&self.env)
            .current_dir(&self.dir);
        command
    }

    /// Whether it succeeds, its output dropped, within the time one run
    /// of a health check has ([`crate::waits::HarnessWaits::health`]): one
    /// still running then, its sandbox's start stuck, say, is ended with
    /// what it started, and hasn't succeeded.
    pub fn succeeds(&self) -> bool {
        self.succeeds_within(crate::waits::HarnessWaits::get().health())
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "polls a health check's process, which nothing announces, until its deadline"
    )]
    fn succeeds_within(&self, wait: Duration) -> bool {
        let mut command = self.command();
        command.stdout(Stdio::null()).stderr(Stdio::null());
        let Ok(child) = link_secretive::process::OwnedChild::spawn(&mut command) else {
            return false;
        };
        let deadline = std::time::Instant::now() + wait;
        loop {
            match child.exited() {
                Ok(true) => return child.finish().is_ok_and(|s| s.success()),
                Ok(false) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                // Out of time, or no longer seen: ended, with its group.
                _ => return false,
            }
        }
    }
}

use crate::constants::{FAILED_MARKS, SAID_BYTES, SAID_LINES};

/// A step that ran to its end: how it ended, and the last lines it wrote
/// on its stderr, each cleaned, for its failure to say why.
pub(super) struct Ran {
    pub(super) status: std::process::ExitStatus,
    said: Vec<String>,
}

impl Ran {
    /// What it said last, a line each after a newline, to follow a
    /// failure's headline: a report holds them as its tail, its record
    /// and the run that ran it too. Empty when it said nothing.
    pub(super) fn said(&self) -> String {
        self.said.iter().map(|line| format!("\n{line}")).collect()
    }
}

/// `command` run to its end, `input` on its stdin when there is one (it
/// may hold secrets, so never an argument), its stderr passed on as it
/// comes (a prompt without its newline too) and its end kept: a sandbox
/// that refuses a step (bubblewrap's "Permission denied") says why only
/// there, and a failure that says only its exit status hides it from the
/// report, its record and the run that ran it.
pub(super) fn run_saying(mut command: Command, input: Option<&[u8]>) -> std::io::Result<Ran> {
    use std::io::{Read, Write};
    command.stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn()?;
    let mut stderr = child.stderr.take();
    let passed = std::thread::spawn(move || {
        let mut kept: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        let Some(stderr) = stderr.as_mut() else {
            return kept;
        };
        // The step's own words, passed on as they come: never Link's.
        let mut passed = link_format::streams::passed(link_format::streams::Stream::Err);
        let mut passing = true;
        while let Ok(read) = stderr.read(&mut chunk) {
            if read == 0 {
                break;
            }
            if passing
                && let Err(err) = passed
                    .write_all(&chunk[..read])
                    .and_then(|()| passed.flush())
            {
                // Still read, so the step never blocks on a full pipe, and
                // kept for its failure's cause.
                passing = false;
                link_format::aside_failed("pass on the step's own words", &err);
            }
            kept.extend_from_slice(&chunk[..read]);
            if kept.len() > SAID_BYTES {
                kept.drain(..kept.len() - SAID_BYTES);
            }
        }
        kept
    });
    if let Some(input) = input {
        let handed = super::hand(&mut child, input);
        if let Err(err) = handed {
            link_format::Reported::reported(child.kill(), "stop the step after its input failed");
            link_format::Reported::reported(
                child.wait(),
                "wait for the step after its input failed",
            );
            return Err(err);
        }
    }
    let status = child.wait()?;
    let kept = passed.join().unwrap_or_else(|_| {
        link_format::aside_failed("read the step's own words", &"its reader stopped early");
        Vec::new()
    });
    Ok(Ran {
        status,
        said: last_lines(&String::from_utf8_lossy(&kept)),
    })
}

/// The last [`SAID_LINES`] lines of `text` with anything in them, each
/// cleaned of what a terminal would act on, after the last as many before
/// them that open with a mark of a failure ([`FAILED_MARKS`]): an installer
/// says what failed, then goes on with what it had begun.
fn last_lines(text: &str) -> Vec<String> {
    let lines: Vec<String> = text
        .lines()
        .map(|line| link_format::clean(line.rsplit('\r').next().unwrap_or(line)))
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    let (before, last) = lines.split_at(lines.len().saturating_sub(SAID_LINES));
    let mut said: Vec<String> = before
        .iter()
        .rev()
        .filter(|line| FAILED_MARKS.iter().any(|mark| line.starts_with(mark)))
        .take(SAID_LINES)
        .cloned()
        .collect();
    said.reverse();
    said.extend_from_slice(last);
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step that fails says why in the words it wrote last on its
    /// stderr, as bubblewrap does refusing the sandbox's launcher, never
    /// only its exit status; one that said nothing adds nothing.
    #[test]
    fn a_failed_step_keeps_what_it_said_last() {
        let dir = link_test_kit::TempDir::new("step-said");
        let refused = step(
            "echo starting >&2; echo 'bwrap: execvp /usr/local/lib/lnk/lnk-sandbox: \
             Permission denied' >&2; exit 1",
            dir.path(),
        );
        let ran = run_saying(refused.command(), None).unwrap();
        assert!(!ran.status.success());
        assert_eq!(
            ran.said(),
            "\nstarting\nbwrap: execvp /usr/local/lib/lnk/lnk-sandbox: Permission denied"
        );
        let quiet = run_saying(step("exit 3", dir.path()).command(), None).unwrap();
        assert_eq!(quiet.status.code(), Some(3));
        assert_eq!(quiet.said(), "");
    }

    /// Only its last lines, each as it last showed and cleaned: a long
    /// installer's output doesn't become the report.
    #[test]
    fn only_the_last_lines_are_kept() {
        let text: String = (1..=20).map(|n| format!("line {n}\n\n")).collect();
        assert_eq!(
            last_lines(&format!("{text}50%\r100% done\x07\n")),
            ["line 17", "line 18", "line 19", "line 20", "100% done"]
        );
    }

    /// What failed is kept though the installer went on to finish other
    /// downloads after it: Hermes's says "pm install failed" last, and why
    /// long before.
    #[test]
    fn what_failed_is_kept_from_before_the_last_lines() {
        let went_on: String = (1..=30).map(|n| format!("  python: {n}%\n")).collect();
        assert_eq!(
            last_lines(&format!(
                "✗ node: libatomic.so.1: cannot open shared object file\n{went_on}✗ pm install failed\n"
            )),
            [
                "✗ node: libatomic.so.1: cannot open shared object file",
                "python: 27%",
                "python: 28%",
                "python: 29%",
                "python: 30%",
                "✗ pm install failed"
            ]
        );
    }

    /// `script` run by `sh` in `dir`, which its environment names, so
    /// whatever it starts is seen as the test's ([`link_test_kit::process::left_under`]).
    fn step(script: &str, dir: &std::path::Path) -> Step {
        Step {
            argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
            env: BTreeMap::from([("STEP_DIR".into(), dir.display().to_string())]),
            dir: dir.to_path_buf(),
        }
    }

    /// A health check that succeeds, or fails, says so.
    #[test]
    fn a_health_check_says_how_it_ended() {
        let dir = link_test_kit::TempDir::new("step");
        assert!(step("exit 0", dir.path()).succeeds_within(Duration::from_secs(30)));
        assert!(!step("exit 3", dir.path()).succeeds_within(Duration::from_secs(30)));
    }

    /// One still running at its deadline, a sandbox's start stuck, say,
    /// hasn't succeeded, and is ended with what it started, even what
    /// ignores being asked to: it never holds up `lnk agent show`.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_health_check_past_its_time_is_ended() {
        let dir = link_test_kit::TempDir::new("step");
        let stuck = "trap '' TERM; sleep 600 & wait";
        // Returning at all is the proof: the test kit's deadline fails a hang.
        assert!(!step(stuck, dir.path()).succeeds_within(Duration::from_millis(300)));
        link_test_kit::wait::eventually(
            "the stuck health check's processes ended",
            Duration::from_secs(10),
            || link_test_kit::process::left_under(dir.path()).is_empty(),
        );
    }
}
