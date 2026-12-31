//! No tracked file is one a `.gitignore` names
//! (`link_repository_check::tracked::ignored`), so no pattern catches a
//! folder of work, as a bare `debug` once caught Vibe Coder's debug skill.
//! The private workspace runs it on its own tree too.

use std::path::Path;

use link_test_kit::{TempDir, env};

#[test]
fn no_tracked_file_is_ignored() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ignored = link_repository_check::tracked::ignored(&root);
    assert!(
        ignored.is_empty(),
        "tracked, yet a .gitignore names them, so a new file beside one is left out: \
         narrow the pattern\n{}",
        ignored.join("\n")
    );
}

#[test]
fn a_pattern_catching_a_tracked_file_is_found() {
    let dir = TempDir::new("ignored-tracked");
    let home = TempDir::new("ignored-tracked-home");
    let git = |args: &[&str]| {
        let output = env::command("git", home.path())
            .args(args)
            .current_dir(dir.path())
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "--quiet"]);
    std::fs::create_dir_all(dir.path().join("skills/debug")).expect("a folder");
    std::fs::write(dir.path().join("skills/debug/SKILL.md"), "# Debug\n").expect("written");
    std::fs::write(dir.path().join("kept.md"), "# Kept\n").expect("written");
    git(&["add", "."]);
    assert!(link_repository_check::tracked::ignored(dir.path()).is_empty());
    std::fs::write(dir.path().join(".gitignore"), "debug\n").expect("written");
    assert_eq!(
        link_repository_check::tracked::ignored(dir.path()),
        ["skills/debug/SKILL.md"]
    );
}
