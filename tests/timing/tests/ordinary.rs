//! `lnk-check` started as root runs its steps as an ordinary account.

#![cfg(target_os = "linux")]

use link_test_kit::{env, gate, temp::TempDir};
use std::path::Path;

link_test_kit::program!(system);

/// Runs `command` in `dir`, which has to succeed.
fn succeeds(dir: &Path, program: &str, args: &[&str]) {
    let ran = env::command(program, dir)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "{program}: {}",
        String::from_utf8_lossy(&ran.stderr)
    );
}

/// A step sees the checkout as its own, may not write where only root may,
/// and leaves its files with the owner the checkout had.
#[test]
fn a_check_started_as_root_runs_as_an_ordinary_account() {
    if !gate::root() || !gate::program("unshare", &["--mount", "true"]) {
        return;
    }
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap();
    let Some(account) = link_test_timing::ordinary::Account::first(&passwd, |home| home.is_dir())
    else {
        gate::lacks("an ordinary account", "/etc/passwd names none", None);
        return;
    };
    let dir = TempDir::new("ordinary");
    let root = dir.path();
    std::fs::create_dir_all(root.join(".cargo")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "").unwrap();
    std::fs::write(root.join(".gitignore"), "/target/\n").unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"example\"\nversion = \"0.0.1\"\nedition = \"2024\"\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        root.join(".cargo/checks.toml"),
        r#"
schema = 1
copies = 1
[[full]]
name = "who"
run = ["sh", "-c", "id -u; stat -c %u .; touch target/made; test ! -w / || echo writable"]
[[session]]
name = "none"
run = ["true"]
"#,
    )
    .unwrap();
    succeeds(root, "git", &["init", "--quiet"]);

    // The toolchain is the person's own, so their environment stays.
    let ran = link_test_timing::checks::program(env!("CARGO_BIN_EXE_lnk-check"))
        .arg("full")
        .current_dir(root)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    let log = std::fs::read_to_string(root.join("target/check/who.log"))
        .unwrap_or_else(|error| panic!("{error}: {said}"));
    let uid = account.uid.to_string();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines[..2], [uid.as_str(), uid.as_str()], "{log}{said}");
    assert!(!log.contains("writable"), "{log}");
    let owner = |path: &str| {
        std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(root.join(path)).unwrap())
    };
    assert_eq!(owner("target/made"), 0);
    assert!(!root.join("target/check/tmp").exists());
}
