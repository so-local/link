//! A report across module calls. A command run for another's own (an
//! inner run, [`INNER`](crate::INNER) set) shows its report without a
//! footer and writes no record: the outer command's report is the one a
//! person reads. So an inner run that fails leaves what it said, its
//! report's words and its trace, in the folder [`INNER`](crate::INNER)
//! names. The run that ran it takes the latest one where it sees the
//! child fail ([`crate::child_failed`]), or else when it fails too, and
//! its report holds the child's words as its tail and the child's steps
//! under its own, each marked with the program it came from. No caller
//! passes anything along.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::{Report, Trace};

/// Set on a command another runs for its own (`link_core::lnk()`): an
/// inner run shows no Next and no report's footer, which are the outer
/// command's. Its value is the folder an inner run that fails leaves its
/// trace in, for the outer report ([`folder`]).
pub const INNER: &str = "LNK_INNER";

/// Set by `lnk box run`, run for another command's own, on the command
/// it runs on a box: the folder there where that command, failing, leaves
/// what it said ([`folder`]) for `lnk box run` to hand up. Unlike
/// [`INNER`], its Next and report stay its own.
pub const HAND_UP: &str = "LNK_HAND_UP";

/// The folder this process's inner runs leave their reports in: under
/// its machine's records, by its process, so it's private and its own.
pub fn folder(records: &Path) -> PathBuf {
    records.join("inner").join(std::process::id().to_string())
}

/// This process's own [`folder`], once its run knows its records.
static HERE: OnceLock<PathBuf> = OnceLock::new();

/// This process's inner runs leave their reports under `records`.
pub(crate) fn hold(records: &Path) {
    let _ = HERE.set(folder(records));
}

/// What an inner run that failed said: the command it was, its report's
/// words (its headline, why and tail, a line each, plain) and its trace.
/// Its own error type, so an error carrying it reads back as the child's,
/// never as words of the run that ran it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inner {
    pub program: String,
    pub said: Vec<String>,
    pub trace: Trace,
}

impl Inner {
    /// What `report`, the end of `program`, says to the run that ran it.
    pub fn of(program: &str, report: &Report) -> Self {
        let said = std::iter::once(report.headline.to_string())
            .chain(report.why.iter().map(ToString::to_string))
            .chain(
                report
                    .tail
                    .iter()
                    .flat_map(|t| t.lines.iter().map(|l| l.as_str().to_string())),
            )
            .filter(|line| !line.trim().is_empty())
            .collect();
        Inner {
            program: program.to_string(),
            said,
            trace: report.trace.clone(),
        }
    }

    /// Read from its JSON, as an inner run left it: none when it isn't one.
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

impl std::fmt::Display for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.program, self.said.join(": "))
    }
}

impl std::error::Error for Inner {}

/// The folder this run leaves what it says in for the run that ran it:
/// the one [`INNER`](crate::INNER) names, for a run here, or else the one
/// [`HAND_UP`](crate::HAND_UP) names, for a run on a box. None when
/// neither names an absolute folder (`1`): nobody takes it.
pub(crate) fn left_for() -> Option<PathBuf> {
    [crate::INNER, crate::HAND_UP].into_iter().find_map(|var| {
        std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|d| d.is_absolute())
    })
}

/// Whether a run that ran this one takes what this one says when it
/// fails: `lnk box run` asks the same of the box's run then.
pub fn leaves() -> bool {
    left_for().is_some()
}

/// Leaves `inner` for the run that ran this one ([`leaves`]): nothing
/// when none takes it, or it can't be written, which never fails the
/// command. `lnk box run` hands up what a box's run left this way.
pub fn leave(inner: &Inner) {
    if let Some(dir) = left_for()
        && let Err(why) = write(&dir, inner)
    {
        crate::aside_failed("leave what failed for the run above", &why);
    }
}

/// Leaves `inner` in `dir`, a [`folder`] of its machine's records: a link
/// at any of them is refused, never followed.
pub(crate) fn write(dir: &Path, inner: &Inner) -> std::io::Result<()> {
    use std::io::Write;
    let parts = || {
        let above = dir.parent()?;
        Some((above.parent()?, above.file_name()?, dir.file_name()?))
    };
    let (records, above, own) =
        parts().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(records)?;
    let folder = link_files::nofollow::Dir::open_unlinked(records)?
        .create_folder(above, 0o700)?
        .create_folder(own, 0o700)?;
    // Its time to the nanosecond, zero-padded, so names sort oldest first.
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let name = format!("{nanos:024}-{}.json", std::process::id());
    let text = serde_json::to_string(inner).map_err(std::io::Error::other)?;
    folder
        .create_new(name.as_ref(), 0o600)?
        .write_all(text.as_bytes())
}

/// What the latest inner run that failed left in `dir`, its steps as from
/// its program, and `dir` emptied: none when none failed.
pub(crate) fn take(dir: &Path) -> Option<Inner> {
    let mut left: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    left.sort();
    let latest = left
        .last()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| Inner::read(&text));
    clear(dir);
    latest.map(|mut inner| {
        inner.trace = inner.trace.from_program(&inner.program);
        inner
    })
}

/// [`take`] from this process's own folder: what the child that just
/// failed said, if it left anything.
pub(crate) fn take_here() -> Option<Inner> {
    take(HERE.get()?)
}

/// The report across module calls, for a run with `records` that is
/// `program`: what an inner run that failed said, and nobody took yet,
/// under its report, and its report left in `to` for the run that ran it.
/// A command that ends with a failing program's exit as its own
/// ([`crate::Done::passed`]) hands up what that program said, as it left it.
pub(crate) fn carry(
    records: Option<&Path>,
    program: &str,
    result: Result<crate::Done, Report>,
    to: Option<&Path>,
) -> Result<crate::Done, Report> {
    let left = records.map(folder);
    let leave = |inner: &Inner| {
        if let Some(to) = to
            && let Err(why) = write(to, inner)
        {
            crate::aside_failed("leave what failed for the run above", &why);
        }
    };
    let result = match (result, &left) {
        (Err(r), Some(dir)) => Err(match take(dir) {
            Some(inner) => r.with_inner(inner),
            None => r,
        }),
        (Ok(done), Some(dir)) if done.passed.is_some_and(|code| code != 0) => {
            if let Some(inner) = take(dir) {
                leave(&inner);
            }
            Ok(done)
        }
        (result, dir) => {
            dir.as_deref().map(clear);
            result
        }
    };
    if let Err(r) = &result {
        leave(&Inner::of(program, r));
    }
    result
}

/// `dir` removed: what an earlier process of the same number left, or
/// what a run that ended well never took.
pub(crate) fn clear(dir: &Path) {
    crate::aside_unless_missing(dir, std::fs::remove_dir_all(dir));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Step, Tail, sentence};

    fn step(what: &str) -> Step {
        Step {
            what: what.into(),
            at: Some(format!("modules/x/src/{what}.rs:1")),
            program: None,
        }
    }

    fn left(steps: &[&str]) -> Inner {
        Inner {
            program: "lnk box list".into(),
            said: vec!["Couldn't list the boxes.".into()],
            trace: Trace {
                steps: steps.iter().map(|s| step(s)).collect(),
            },
        }
    }

    #[test]
    fn the_latest_inner_failure_is_taken_once_as_from_its_program() {
        let temp = link_test_kit::TempDir::new("inner");
        let dir = temp.join("trace");
        clear(&dir);
        write(&dir, &left(&["earlier"])).unwrap();
        write(&dir, &left(&["listing", "reading"])).unwrap();
        let taken = take(&dir).unwrap();
        assert_eq!(
            taken
                .trace
                .steps
                .iter()
                .map(|s| s.what.as_str())
                .collect::<Vec<_>>(),
            ["listing", "reading"]
        );
        assert!(
            taken
                .trace
                .steps
                .iter()
                .all(|s| s.program.as_deref() == Some("lnk box list"))
        );
        assert_eq!(taken.said, ["Couldn't list the boxes."]);
        assert!(!dir.exists());
        assert!(take(&dir).is_none());
    }

    /// What a child says is its report's words, a line each: its
    /// headline, why and tail, as a person read them.
    #[test]
    fn a_childs_words_are_its_headline_why_and_tail() {
        let report = Report::error(sentence!("Couldn't read your agent's sandbox file."))
            .why(crate::prose!("Its schema is unfinished."))
            .tail(Tail::last("in sandbox.toml\nexpected `]`\n", 5));
        let inner = Inner::of("lnk agent start", &report);
        assert_eq!(
            inner.said,
            [
                "Couldn't read your agent's sandbox file.",
                "Its schema is unfinished.",
                "in sandbox.toml",
                "expected `]`",
            ]
        );
        let text = serde_json::to_string(&inner).unwrap();
        assert_eq!(Inner::read(&text), Some(inner));
        assert!(Inner::read("{\"program\":\"lnk box list\"}").is_none());
    }
}
