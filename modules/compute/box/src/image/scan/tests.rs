//! A stopped keyring keeps an empty coordination inode. The owning module
//! declares that exact path; no arbitrary empty or hidden file is exempt.

use super::*;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

fn kept(home: &Path) -> link_core::uninstall::Kept {
    serde_json::from_value(serde_json::json!({"parts": [{
        "name": "agents", "about": "agents",
        "paths": [home.join(".lnk/safe/agents"), home.join(".lnk/safe/agents/credentials")],
        "coordination": [home.join(".lnk/safe/agents/credentials/.lock")]
    }]}))
    .unwrap()
}

fn scan(home: &Path, kept: &link_core::uninstall::Kept) -> Vec<String> {
    let stdout = home.join("scan.out");
    let stderr = home.join("scan.err");
    let mut command = link_test_kit::env::command("sh", home);
    command
        .arg("-c")
        .arg(held_script(kept).unwrap())
        .stdout(Stdio::from(std::fs::File::create(&stdout).unwrap()))
        .stderr(Stdio::from(std::fs::File::create(&stderr).unwrap()));
    let mut child = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::wait::eventually(
        "the local image secret scan ended",
        Duration::from_secs(10),
        || child.try_status().unwrap(),
    );
    child.stop();
    assert!(
        status.success(),
        "{}",
        std::fs::read_to_string(stderr).unwrap()
    );
    std::fs::read_to_string(stdout)
        .unwrap()
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(path, _)| *path != UNREAD)
        .map(|(path, _)| path.to_string())
        .collect()
}

fn fixture() -> (link_test_kit::TempDir, PathBuf) {
    let home = link_test_kit::TempDir::new("image-keyring-lock");
    let dir = home.join(".lnk/safe/agents/credentials");
    std::fs::create_dir_all(&dir).unwrap();
    (home, dir)
}

#[test]
fn a_declared_empty_keyring_coordinator_does_not_make_an_image_hold_credentials() {
    let (home, dir) = fixture();
    // This is the exact file a real Keyring::bind then unbind retains;
    // the binding crate's regression verifies its type, size and inode.
    std::fs::write(dir.join(".lock"), "").unwrap();
    let found = scan(&home, &kept(&home));
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn declared_paths_with_spaces_and_quotes_are_passed_as_paths() {
    let root = link_test_kit::TempDir::new("image-quoted-coordinator");
    let home = root.join("owner's files");
    let dir = home.join(".lnk/safe/agents/credentials");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".lock"), "").unwrap();
    assert!(scan(&home, &kept(&home)).is_empty());
    std::fs::write(dir.join("still-private.json"), "credential").unwrap();
    assert!(!scan(&home, &kept(&home)).is_empty());
}

#[test]
fn bindings_unknown_files_and_nonempty_or_linked_coordinators_still_refuse() {
    let (home, dir) = fixture();
    let marker = dir.join(".lock");
    std::fs::write(&marker, "").unwrap();
    for (name, bytes) in [
        ("agent-1.json", "credential"),
        ("unknown", ""),
        ("unknown\nentry", ""),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        assert!(!scan(&home, &kept(&home)).is_empty(), "{name}");
        std::fs::remove_file(path).unwrap();
    }
    std::fs::write(&marker, "unexpected contents").unwrap();
    assert!(!scan(&home, &kept(&home)).is_empty());
    std::fs::remove_file(&marker).unwrap();
    std::fs::create_dir(&marker).unwrap();
    assert!(!scan(&home, &kept(&home)).is_empty());
    std::fs::remove_dir(&marker).unwrap();
    let elsewhere = home.join("not-a-coordinator");
    std::fs::write(&elsewhere, "").unwrap();
    std::os::unix::fs::symlink(elsewhere, marker).unwrap();
    assert!(!scan(&home, &kept(&home)).is_empty());
}

#[test]
fn an_undeclared_or_multiply_linked_coordinator_still_refuses() {
    let (home, dir) = fixture();
    let marker = dir.join(".lock");
    std::fs::write(&marker, "").unwrap();
    let mut undeclared = kept(&home);
    undeclared.parts[0].coordination.clear();
    assert!(!scan(&home, &undeclared).is_empty());
    std::fs::hard_link(marker, home.join("another-link")).unwrap();
    assert!(!scan(&home, &kept(&home)).is_empty());
}

#[test]
fn coordination_outside_its_parts_protected_paths_is_refused() {
    let (home, _) = fixture();
    for path in [
        "relative/.lock",
        "/another-part/.lock",
        "/safe/../another-part/.lock",
        "/safe/line\n.lock",
    ] {
        let mut given = kept(&home);
        given.parts[0].coordination = vec![path.into()];
        assert!(held_script(&given).is_err(), "{path:?}");
    }
    let mut traversing = kept(&home);
    traversing.parts[0].coordination =
        vec![home.join(".lnk/safe/agents/credentials/../other/.lock")];
    assert!(held_script(&traversing).is_err());
}

#[test]
fn a_link_in_a_coordinators_ancestors_still_refuses() {
    let (home, dir) = fixture();
    std::fs::write(dir.join(".lock"), "").unwrap();
    let target = home.join("original-credentials");
    std::fs::rename(&dir, &target).unwrap();
    std::os::unix::fs::symlink(target, dir).unwrap();
    assert!(!scan(&home, &kept(&home)).is_empty());
}

#[test]
fn an_unreadable_declared_coordinator_still_refuses() {
    if !link_test_kit::gate::ordinary() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let (home, dir) = fixture();
    let marker = dir.join(".lock");
    std::fs::write(&marker, "").unwrap();
    std::fs::set_permissions(marker, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert!(!scan(&home, &kept(&home)).is_empty());
}
