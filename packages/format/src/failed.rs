//! A step that couldn't be done and goes on regardless, said where it
//! happened: a clean-up, a signal, a send to a listener that's gone.

use std::fmt::Display;
use std::path::Path;

use crate::{Prose, Report, Sentence};

/// Says on stderr, as [`crate::aside`] does, that `what` couldn't be done and
/// why: "Couldn't remove the staging folder." with `why` under it.
pub fn aside_failed(what: &str, why: &dyn Display) {
    crate::aside(
        Report::warning(Sentence::adopt(&format!("Couldn't {what}.")))
            .why(Prose::from(Sentence::adopt(&why.to_string()))),
    );
}

/// What an error carries of a child's own errors.
#[derive(serde::Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Limits {
    /// The most of a child's stderr an error carries, its last bytes.
    said_bytes: usize,
}

/// The limits, read once.
fn limits() -> &'static Limits {
    static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
        toml::from_str(include_str!("failed.toml")).expect("failed.toml is the said limits")
    });
    &LIMITS
}

/// The most of a child's stderr an error carries, its last bytes.
pub fn said_bytes() -> usize {
    limits().said_bytes
}

/// The last [`said_bytes`] of `stderr`, starting on a whole character.
pub fn said_tail(stderr: &[u8]) -> &[u8] {
    let from = stderr.len().saturating_sub(said_bytes());
    // A cut inside a character leaves its continuation bytes, never more
    // than three, which start no character of their own.
    let torn = stderr[from..]
        .iter()
        .take(3)
        .take_while(|&&byte| byte & 0b1100_0000 == 0b1000_0000)
        .count();
    &stderr[from + torn..]
}

/// What a child said on its stderr, its last [`said_bytes`] bytes, as it
/// wrote them, trimmed, for an error that shows them whole.
pub fn said_as_written(stderr: &[u8]) -> String {
    String::from_utf8_lossy(said_tail(stderr))
        .trim()
        .to_string()
}

/// Adds `more` to what a child has said so far, keeping only its last
/// [`said_bytes`] bytes, for a reader that takes its stderr as it comes.
pub fn keep_said(kept: &mut Vec<u8>, more: &[u8]) {
    kept.extend_from_slice(more);
    let over = kept.len().saturating_sub(said_bytes());
    kept.drain(..over);
}

/// Reads `stderr` as it comes on a thread of its own, so its child never
/// blocks on a full pipe, keeping its last [`said_bytes`] bytes. The
/// thread ends with the stream, so it never outlives its child.
pub fn keep_stderr(
    mut stderr: impl std::io::Read + Send + 'static,
) -> std::sync::Arc<std::sync::Mutex<Vec<u8>>> {
    let kept = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = kept.clone();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match stderr.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    let mut keep = keep.lock().unwrap_or_else(|e| e.into_inner());
                    keep_said(&mut keep, &chunk[..read]);
                }
                Err(why) => {
                    let mut keep = keep.lock().unwrap_or_else(|e| e.into_inner());
                    keep_said(
                        &mut keep,
                        format!("(its errors couldn't be read: {why})").as_bytes(),
                    );
                    break;
                }
            }
        }
    });
    kept
}

/// What a child said on its stderr, its last [`said_bytes`] bytes, cleaned
/// and on one line, for the cause of its failure.
pub fn said(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(said_tail(stderr));
    text.lines()
        .map(|line| crate::clean(line).trim().to_string())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Says on stderr that the program `what` ran ended in failure, how and
/// what it said: nothing when it ended well.
pub fn aside_ended(what: &str, output: &std::process::Output) {
    if output.status.success() {
        return;
    }
    let said = said(&output.stderr);
    let why = match said.is_empty() {
        true => output.status.to_string(),
        false => format!("{}: {said}", output.status),
    };
    aside_failed(what, &why);
}

/// What a program `what` ran answered, when it ran and ended well; else
/// said on stderr, with how it ended and what it said, and none.
pub fn answered(
    what: &str,
    output: std::io::Result<std::process::Output>,
) -> Option<std::process::Output> {
    match output {
        Ok(output) if output.status.success() => Some(output),
        Ok(output) => {
            aside_ended(what, &output);
            None
        }
        Err(why) => {
            aside_failed(what, &why);
            None
        }
    }
}

/// [`answered`], what the program said on stderr as it answered well
/// passed on, each line cleaned: a warning of its own is the person's to
/// read, whoever asked it.
pub fn answered_aloud(
    what: &str,
    output: std::io::Result<std::process::Output>,
) -> Option<std::process::Output> {
    use std::io::Write;
    let output = answered(what, output)?;
    let said: String = String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(|line| crate::clean(line) + "\n")
        .collect();
    let mut stderr = crate::streams::passed(crate::streams::Stream::Err);
    if let Err(why) = stderr.write_all(said.as_bytes()) {
        aside_failed(&format!("pass on what was said to {what}"), &why);
    }
    Some(output)
}

/// A result that's said when it failed and otherwise dropped, for a step
/// whose failure doesn't stop the work.
pub trait Reported {
    /// Says `what` couldn't be done, with why, when this is an error.
    fn reported(self, what: &str);
}

impl<T, E: Display> Reported for Result<T, E> {
    fn reported(self, what: &str) {
        if let Err(why) = self {
            aside_failed(what, &format!("{why:#}"));
        }
    }
}

/// Says a removal of `path` failed, unless there was nothing to remove.
pub fn aside_unless_missing(path: &Path, result: std::io::Result<()>) {
    if let Err(why) = result
        && why.kind() != std::io::ErrorKind::NotFound
    {
        aside_failed(&format!("remove {}", path.display()), &why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_path_is_nothing_to_say_and_other_errors_are_said() {
        let gone = std::io::Error::from(std::io::ErrorKind::NotFound);
        aside_unless_missing(Path::new("/nowhere"), Err(gone));
        aside_unless_missing(Path::new("/nowhere"), Ok(()));
        Err::<(), _>("it broke").reported("do the thing");
    }

    #[test]
    fn a_tail_keeps_the_last_bytes_and_starts_on_a_whole_character() {
        let most = said_bytes();
        let mut stderr = vec![b'x'; most + 10];
        stderr.extend_from_slice("end".as_bytes());
        assert_eq!(said_tail(&stderr).len(), most);
        assert!(said_tail(&stderr).ends_with(b"end"));
        // A cut one byte into a three-byte character drops its rest.
        let mut torn = vec![b'x'; 10];
        torn.extend_from_slice("\u{20AC}".as_bytes());
        torn.extend(std::iter::repeat_n(b'y', most - 2));
        assert_eq!(said_as_written(&torn), "y".repeat(most - 2));
        assert_eq!(said(b"one\n\ntwo\n"), "one / two");
    }

    #[test]
    fn what_is_kept_is_the_last_bytes_said() {
        let mut kept = Vec::new();
        keep_said(&mut kept, &vec![b'a'; said_bytes()]);
        keep_said(&mut kept, b"bc");
        assert_eq!(kept.len(), said_bytes());
        assert!(kept.ends_with(b"abc"));
    }
}
