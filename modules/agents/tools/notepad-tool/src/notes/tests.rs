use super::*;

#[cfg(target_os = "macos")]
#[test]
fn notes_are_saved_beneath_a_parent_seatbelt_does_not_let_notepad_read() {
    const ROOT: &str = "LNK_TEST_NOTES_PARENT";
    if let Some(root) = std::env::var_os(ROOT).map(std::path::PathBuf::from) {
        assert!(nofollow::Dir::open(&root).is_err());
        let notes = Notes::new(&root, "memory/notes.md", 4096).unwrap();
        assert_eq!(
            notes
                .remember("My owner's favorite color is teal.", None)
                .unwrap()
                .done,
            "added"
        );
        assert!(std::fs::read(root.join("private")).is_err());
        return;
    }
    if !link_test_kit::gate::program(
        "/usr/bin/sandbox-exec",
        &["-p", "(version 1)(allow default)", "/usr/bin/true"],
    ) {
        return;
    }
    let temp = link_test_kit::TempDir::new("notes-seatbelt");
    let root = temp.canonicalize().unwrap();
    std::fs::create_dir(root.join("memory")).unwrap();
    std::fs::write(root.join("private"), "unrelated private data").unwrap();
    let escaped = root
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let profile = format!(
        "(version 1)(allow default)(deny file-read-data (literal \"{escaped}\") (literal \"{escaped}/private\"))"
    );
    let output = link_test_kit::env::command("/usr/bin/sandbox-exec", &temp)
        .args(["-p", &profile])
        .arg(link_secretive::process::program().unwrap())
        .args([
            "--exact",
            "notes::tests::notes_are_saved_beneath_a_parent_seatbelt_does_not_let_notepad_read",
            "--nocapture",
        ])
        .env(ROOT, &root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        std::fs::read_to_string(root.join("memory/notes.md"))
            .unwrap()
            .contains("teal")
    );
}

fn folder(name: &str) -> link_test_kit::TempDir {
    let root = link_test_kit::TempDir::new(&format!("notes-{name}"));
    std::fs::create_dir_all(root.join("memory")).unwrap();
    root
}

#[test]
fn notes_are_added_changed_and_forgotten() {
    let root = folder("write");
    let file = root.join("memory/notes.md");
    let notes = Notes::new(&root, "memory/notes.md", 200).unwrap();
    assert_eq!(notes.path(), "memory/notes.md");
    let added = notes.remember("Maya is my\n sister.", None).unwrap();
    assert_eq!((added.done, added.bytes), ("added", 21));
    notes.remember("Lunch is at noon.", None).unwrap();
    assert_eq!(
        notes.remember("Maya is my sister.", None).unwrap().done,
        "unchanged"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "- Maya is my sister.\n- Lunch is at noon.\n"
    );
    let changed = notes.remember("Lunch is at one.", Some("Lunch")).unwrap();
    assert_eq!(changed.done, "changed");
    // A piece of text held by none, or by two, changes nothing.
    assert!(notes.remember("x", Some("dinner")).is_err());
    assert!(notes.remember("x", Some("is")).is_err());
    assert_eq!(notes.remember("", Some("Maya")).unwrap().done, "forgot");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "- Lunch is at one.\n"
    );
    assert!(notes.remember("  ", None).is_err());
}

/// A note says the conversation it was saved in, is noted once
/// wherever it's said again, and is the user's alone on disk; one
/// that looks like it holds a secret is refused, nothing written.
#[test]
fn notes_say_where_they_were_saved_and_never_hold_a_secret() {
    use std::os::unix::fs::PermissionsExt;
    let root = folder("from");
    let file = root.join("memory/notes.md");
    // Kept before, open to every user: private once opened.
    std::fs::write(&file, "").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let notes = Notes::new(&root, "memory/notes.md", 400).unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let added = notes
        .remember_from("Maya is my sister.", None, Some("telegram:42"))
        .unwrap();
    assert_eq!(added.done, "added");
    assert_eq!(
        notes
            .remember_from("Maya is my sister.", None, Some("chat:mainmainmain"))
            .unwrap()
            .done,
        "unchanged"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "- Maya is my sister. (from telegram:42)\n"
    );
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    for secret in [
        "The gym locker code is 4821.",
        "Wifi password: hunter2",
        "Key sk-abcdefghijklmnopqrstuv",
    ] {
        let why = notes
            .remember_from(secret, None, Some("telegram:42"))
            .unwrap_err()
            .to_string();
        assert!(why.contains("nothing was noted"), "{why}");
    }
    assert_eq!(
        notes
            .remember_from("", Some("Maya"), Some("telegram:42"))
            .unwrap()
            .done,
        "forgot"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
}

#[test]
fn notes_never_grow_past_their_most() {
    let root = folder("most");
    let file = root.join("memory/notes.md");
    let notes = Notes::new(&root, "memory/notes.md", 40).unwrap();
    notes.remember("a short one", None).unwrap();
    let err = notes.remember(&"long ".repeat(10), None).unwrap_err();
    assert!(format!("{err}").contains("past their most (40)"), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "- a short one\n");
    // Past it by hand: forgetting still shrinks it.
    std::fs::write(&file, format!("- {}\n- old\n", "x".repeat(60))).unwrap();
    assert!(notes.remember("new", None).is_err());
    assert_eq!(notes.remember("", Some("old")).unwrap().done, "forgot");
}

#[test]
fn notes_are_never_written_through_a_link_or_outside() {
    let root = folder("links");
    let elsewhere = folder("elsewhere");
    // The notes' folder a link: refused, nothing written there.
    std::fs::remove_dir(root.join("memory")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, root.join("memory")).unwrap();
    let notes = Notes::new(&root, "memory/notes.md", 100).unwrap();
    assert!(notes.remember("x", None).is_err());
    assert!(!elsewhere.join("notes.md").exists());
    for bad in [
        "/elsewhere/notes.md",
        "memory/../x.md",
        "memory/notes.txt",
        ".hidden/notes.md",
        "",
    ] {
        assert!(Notes::new(&root, bad, 100).is_err(), "{bad}");
    }
}
