//! What a check run left in the checkout: `git status` before the run and
//! after it, so a run that writes a file no `.gitignore` names, or
//! changes a tracked one, fails with the list, while what the person had
//! already changed before it started never does.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::Path;

/// Each path `git status` shows in the checkout holding a root, with what
/// it holds: its status and, for a file still there, its bytes' hash, so
/// a run that changes a file the person had already changed shows too.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Status(BTreeMap<String, u64>);

/// The checkout's status, from `root`, a folder in it.
pub fn status(root: &Path) -> Result<Status, String> {
    let output = crate::checks::program("git")
        .args([
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ])
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("running git status: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git status failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let top = crate::checks::program("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("running git rev-parse: {error}"))?;
    if !top.status.success() {
        return Err(format!(
            "git rev-parse failed: {}",
            String::from_utf8_lossy(&top.stderr).trim()
        ));
    }
    let top = std::path::PathBuf::from(String::from_utf8_lossy(&top.stdout).trim());
    let mut shown = BTreeMap::new();
    let mut entries = output.stdout.split(|byte| *byte == 0);
    while let Some(entry) = entries.next() {
        if entry.is_empty() {
            continue;
        }
        if entry.len() < 4 {
            return Err(format!(
                "git status said {:?}, not a status and a path",
                String::from_utf8_lossy(entry)
            ));
        }
        let code = String::from_utf8_lossy(&entry[..2]).into_owned();
        let path = String::from_utf8_lossy(&entry[3..]).into_owned();
        // A rename or copy names the old path next, which the new one's
        // status already covers.
        if code.starts_with('R') || code.starts_with('C') {
            entries.next();
        }
        let mut hasher = std::hash::DefaultHasher::new();
        code.hash(&mut hasher);
        match std::fs::read(top.join(&path)) {
            Ok(bytes) => bytes.hash(&mut hasher),
            // Gone, or a folder: its status alone says what it is.
            Err(error) => error.kind().hash(&mut hasher),
        }
        shown.insert(path, hasher.finish());
    }
    Ok(Status(shown))
}

/// The paths the run made or changed: shown after it, and not shown, or
/// shown holding something else, before it.
pub fn left(before: &Status, after: &Status) -> Vec<String> {
    after
        .0
        .iter()
        .filter(|(path, held)| before.0.get(*path) != Some(*held))
        .map(|(path, _)| path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::{TempDir, env};

    fn git(home: &Path, at: &Path, args: &[&str]) {
        let output = env::command("git", home)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(at)
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn a_run_is_held_to_what_it_left_and_never_to_the_persons_work() {
        let dir = TempDir::new("left");
        let home = TempDir::new("left-home");
        let (at, home) = (dir.path(), home.path());
        git(home, at, &["init", "--quiet"]);
        for (file, text) in [
            (".gitignore", "target/\n"),
            ("kept.txt", "kept\n"),
            ("mine.txt", "mine\n"),
            ("theirs.txt", "theirs\n"),
        ] {
            std::fs::write(at.join(file), text).expect("written");
        }
        git(home, at, &["add", "."]);
        git(home, at, &["commit", "--quiet", "-m", "start"]);
        // The person's own work, before the run.
        std::fs::write(at.join("mine.txt"), "mine, changed\n").expect("written");
        std::fs::write(at.join("draft.txt"), "draft\n").expect("written");
        std::fs::write(at.join("theirs.txt"), "theirs, changed\n").expect("written");
        let before = status(at).expect("status");
        assert_eq!(
            left(&before, &status(at).expect("status")),
            Vec::<String>::new()
        );
        // The run: an ignored build, a stray file, a tracked file changed,
        // and a file the person had changed, changed again.
        std::fs::create_dir_all(at.join("target")).expect("a folder");
        std::fs::write(at.join("target/out"), "built\n").expect("written");
        std::fs::create_dir_all(at.join("web/.cache")).expect("a folder");
        std::fs::write(at.join("web/.cache/stray"), "stray\n").expect("written");
        std::fs::write(at.join("kept.txt"), "rewritten\n").expect("written");
        std::fs::write(at.join("theirs.txt"), "theirs, changed again\n").expect("written");
        let after = status(at).expect("status");
        assert_eq!(
            left(&before, &after),
            ["kept.txt", "theirs.txt", "web/.cache/stray"]
        );
    }
}
