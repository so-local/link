//! What release a Link program is, as it says itself, and whether root's
//! copy of one is of a newer release than yours: another user of this
//! machine may follow a newer `lnk`, and every user calls that one copy.

use std::path::{Path, PathBuf};

use anyhow::Context;
use link_format::WithinExt;
use link_version::Version;

/// `0.0.1` from the `--version` line of the program at `binary`: `lnk
/// 0.0.1` (lnk and the modules, whose commands are named `lnk`) or
/// `lnk-<name> 0.0.1`.
pub fn version_of(binary: &Path) -> anyhow::Result<Version> {
    let output = link_secretive::process::command(binary)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .within(format!("running {}", binary.display()))?;
    let text = String::from_utf8_lossy(&output.stdout);
    parse_version_line(&text)
        .filter(|_| output.status.success())
        .and_then(|v| v.parse().ok())
        .with_context(|| {
            let said = link_format::said(&output.stderr);
            let said = match said.is_empty() {
                true => String::new(),
                false => format!(", and said {said}"),
            };
            format!(
                "{} reported {:?}{said}",
                binary.display(),
                link_format::clean(text.trim())
            )
        })
}

/// The version in a `lnk 0.0.1` or `lnk-<name> 0.0.1` line.
fn parse_version_line(text: &str) -> Option<String> {
    // The first line: lnk's own then says where it runs from.
    let (name, version) = text.trim().lines().next()?.split_once(' ')?;
    (name == "lnk" || name.starts_with("lnk-")).then(|| version.trim().to_string())
}

/// Whether root's copy at `root` is of a newer release than `yours`. One
/// that isn't there isn't, and neither is one that can't say its version,
/// which is said aside: copying it again is what mends it.
pub fn newer_than(root: &Path, yours: &Version) -> bool {
    if !root.exists() {
        return false;
    }
    match version_of(root) {
        Ok(version) => version > *yours,
        Err(err) => {
            link_format::aside_failed(
                &format!("ask {} which release it is", root.display()),
                &format!("{err:#}"),
            );
            false
        }
    }
}

/// A program [`newer_copy`] takes for root's copy, in a test: a debug
/// build alone reads it, and compares it as a released build would.
pub const TEST_NEWER_COPY: &str = "LNK_TEST_NEWER_COPY";

/// Root's copy of this program, at `installed`, when it's of a newer
/// release than this one: that copy then sets itself up, and this one
/// never takes its place. A build from source has no release to compare,
/// so it replaces any.
pub fn newer_copy(installed: &Path) -> Option<PathBuf> {
    let (root, compared) = match link_secretive::test_var(TEST_NEWER_COPY) {
        Some(copy) => (PathBuf::from(copy), true),
        None => (installed.to_path_buf(), crate::RELEASED),
    };
    (compared && newer_than(&root, &link_version::version())).then_some(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_lines() {
        assert_eq!(parse_version_line("lnk 0.0.2\n").as_deref(), Some("0.0.2"));
        assert_eq!(
            parse_version_line("lnk 0.0.2\n  /usr/local/bin/lnk (installed)\n").as_deref(),
            Some("0.0.2")
        );
        assert_eq!(
            parse_version_line("lnk-otter 0.0.2").as_deref(),
            Some("0.0.2")
        );
        assert_eq!(parse_version_line("other 0.0.2"), None);
        assert_eq!(parse_version_line("lnk"), None);
        assert_eq!(parse_version_line(""), None);
    }

    /// Root's copy is newer only by its version: an earlier or the same
    /// release isn't, nor is one missing or one that can't say.
    #[test]
    fn a_copy_is_newer_by_the_version_it_says() {
        let dir = link_test_kit::TempDir::new("root-copy");
        let root = dir.join("lnk-secret");
        let yours: Version = "0.0.9".parse().unwrap();
        assert!(!newer_than(&root, &yours), "none there");
        for (says, newer) in [
            ("echo 'lnk-secret 0.0.10'", true),
            ("echo 'lnk-secret 0.0.9'", false),
            ("echo 'lnk-secret 0.0.8'", false),
            ("echo broken", false),
            ("echo 'lnk-secret 0.0.10'; exit 1", false),
        ] {
            link_test_kit::write_program(&root, format!("#!/bin/sh\n{says}\n")).unwrap();
            assert_eq!(newer_than(&root, &yours), newer, "{says}");
        }
    }
}
